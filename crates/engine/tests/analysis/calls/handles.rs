//! Method handle name references in the read-only Java call hierarchy.
use super::{Config, Engine, IN, OUT, Result, calls, fs, json};

#[tokio::test]
async fn handle_factories_resolve_by_declaring_class_staticness_and_method_type() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Samples.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-handles/handles/Samples.java"),
    )?;
    let e = Engine::new(&[root.path().to_owned()], Config::default())?;
    let read = &[
        "",
        ".absent()",
        ".classForName()",
        ".direct()",
        ".directLookup()",
        ".localClass()",
        ".localLookup()",
        ".mirror()",
        ".parameter(MethodType)",
        ".reference(Base)",
        ".repeated()",
        ".returned()",
        ".special()",
        ".typed(Lookup)",
    ][..];
    for (name, names) in [
        ("Base.read", read),
        ("Child.read", read),
        ("Base.echo", &[".simple()"]),
        (
            "Base.pick(int)",
            &[
                ".arrayType()",
                ".listType()",
                ".localType()",
                ".numeric()",
                ".twisted()",
                ".typeType()",
            ],
        ),
        ("Base.pick(String)", &[".any(MethodType)", ".textual()"]),
        ("Base.wide", &[".stat()"]),
        ("Base.hidden", &[]),
        ("Unrelated.read", &[".foreign()"]),
    ] {
        let tree = calls(&e, &format!("handles.{name}"), IN, json!({"depth": 1})).await?;
        let paths = tree
            .lines()
            .skip(1)
            .map(|line| {
                line.split_once("treePath=[\"handles.Samples")
                    .and_then(|(_, s)| s.strip_suffix("\"]]"))
                    .unwrap_or(line)
            })
            .collect::<Vec<_>>();
        assert_eq!(paths, names, "{tree}");
        if name.ends_with(".read") && !name.starts_with("Unrelated") {
            assert!(tree.contains("repeated() [2 usages,"), "{tree}");
        }
        assert_eq!(
            tree.contains("typed(Lookup) [2 usages"),
            name == "Child.read",
            "{tree}"
        );
    }
    if rivo_toolchain::jdk::java_home().is_some() {
        for (caller, target) in [("direct", "findVirtual"), ("special", "findSpecial")] {
            let tree = calls(
                &e,
                &format!("handles.Samples.{caller}"),
                OUT,
                json!({"depth":1}),
            )
            .await?;
            assert!(!tree.contains("handles.Base.read"), "{tree}");
            assert!(
                tree.contains(target) && tree.contains("methodType("),
                "{tree}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn private_reflective_searches_cover_the_top_level_type_only() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Owner.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-handles/Owner.java"),
    )?;
    let e = Engine::new(&[root.path().to_owned()], Config::default())?;
    for (target, sources) in [
        (
            "value",
            &[
                "Inner.declared()",
                "declared()",
                "local()",
                "Inner.nested()",
                "Inner.pub()",
                "pub()",
            ][..],
        ),
        ("Inner.value", &["nested()"]),
        ("mode", &["local()", "Inner.nested()"]),
    ] {
        let tree = calls(
            &e,
            &format!("checked.Owner.{target}"),
            IN,
            json!({"depth":1}),
        )
        .await?;
        let paths = tree
            .lines()
            .skip(1)
            .map(|line| {
                line.split_once("treePath=[\"checked.Owner.")
                    .and_then(|(_, tail)| tail.strip_suffix("\"]]"))
                    .unwrap_or(line)
            })
            .collect::<Vec<_>>();
        assert_eq!(paths, sources, "{tree}");
        assert!(!tree.contains("Other.external"), "{tree}");
    }
    Ok(())
}
