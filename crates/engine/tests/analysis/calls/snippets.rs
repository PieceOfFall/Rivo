//! JShell roots are virtual files. Field names survive across calls and
//! statement indices follow source order within this fresh project.
use super::{Config, Engine, IN, Result, calls, fs, json};

#[tokio::test]
async fn incoming_snippet_members_keep_fields_and_statement_identity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Examples.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-snippet/Examples.java"),
    )?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let options = json!({"depth":1,"maxChildren":100});
    let base = calls(&e, "eg.Base.score()", IN, options.clone()).await?;
    assert_eq!(base.lines().count(), 8, "{base}");
    assert_eq!(
        base.matches("REPL.$$jshell_root_class$$").count(),
        6,
        "{base}"
    );
    assert!(base.contains("combined [2 usages,"), "{base}");
    for name in [
        "eg.Examples.actual(Base)",
        "$$0.saved",
        "$$0.combined",
        "$$1.r",
        "_$$jshell_holder_method$$0()",
        "_$$jshell_holder_method$$2()",
        "_$$jshell_holder_method$$3()",
    ] {
        assert!(base.contains(name), "{name} {base}");
    }
    assert_eq!(base.matches("../Examples.java").count(), 6, "{base}");
    for (query, index) in [
        ("eg.Base.score(int)", 1),
        ("eg.Base.make", 2),
        ("eg.Unrelated.score", 4),
    ] {
        let tree = calls(&e, query, IN, options.clone()).await?;
        assert_eq!(tree.lines().count(), 2, "{tree}");
        assert!(
            tree.contains(&format!("_$$jshell_holder_method$${index}()")),
            "{tree}"
        );
    }
    let derived = calls(&e, "eg.Derived.score", IN, options.clone()).await?;
    assert_eq!(derived, base);
    assert_eq!(calls(&e, "eg.Base.score()", IN, options).await?, base);
    let leaf = calls(
        &e,
        "eg.Base.score()",
        IN,
        json!({"treePath":["REPL.$$jshell_root_class$$0.saved"],"depth":1}),
    )
    .await?;
    assert_eq!(leaf.lines().count(), 1);
    assert!(leaf.contains("saved [filePath="), "{leaf}");
    Ok(())
}
