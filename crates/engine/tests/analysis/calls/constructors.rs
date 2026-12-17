//! Distinguish class roots from an actual constructor chain.
use super::{Arc, Config, Engine, IN, OUT, Result, calls, fs, json};

fn project() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Runner.java"),
        r#"package link;
class Parent {
    Parent() {}
    Parent(int n) {}
    Parent(String text) {}
}
class Sub extends Parent {
    Sub() { this("ok"); }
    Sub(String text) { super(text); }
    Sub(int number) { super(number); }
}
class Child extends Parent {
    Child(int n) {}
}
class Single extends Parent {
    Single(String value) { super(value); }
}
class Maker { Single other = null, item = new Single("ok"); }
class Runner {
    void build(){ new Sub(); new Child(3); }
}
"#,
    )?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    Ok((dir, engine))
}

#[tokio::test]
async fn explicit_constructor_delegation_follows_overloads_and_implicit_super_once() -> Result<()> {
    let (_root, e) = project()?;
    let out = calls(&e, "link.Runner.build", OUT, json!({"depth":3})).await?;
    assert!(
        out.contains(r#"["link.Sub()","link.Sub(String)","link.Parent(String)"]"#),
        "{out}"
    );
    assert!(
        out.contains(r#"["link.Child(int)","link.Parent()"]"#),
        "{out}"
    );
    assert!(
        !out.contains("link.Sub(int)") && !out.contains("link.Parent(int)"),
        "{out}"
    );
    assert!(!out.contains(r#"["link.Sub()","link.Parent()"]"#), "{out}");
    Ok(())
}

#[tokio::test]
async fn incoming_constructor_calls_are_visible_across_delegation() -> Result<()> {
    let (root, _) = project()?;
    let e = Engine::new(
        &[root.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let callers = calls(&e, "link.Parent(String)", IN, json!({"depth":3})).await?;
    assert!(
        callers.contains(r#"["link.Sub(String)","link.Sub()","link.Runner.build()"]"#),
        "{callers}"
    );
    assert!(
        !callers.contains("link.Sub(int)") && !callers.contains("link.Child"),
        "{callers}"
    );
    Ok(())
}

#[tokio::test]
async fn explicit_java_constructors_are_addressed_as_members_in_strict_mode() -> Result<()> {
    let (_root, e) = project()?;
    for name in ["link.Parent", "link.Parent()", "link.Parent(String)"] {
        let err = calls(&e, name, OUT, json!({}))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("No callable symbol found"), "{name}: {err}");
    }
    // With a complete Java 8 SDK, the full-pattern pass also finds a
    // method in Nashorn's embedded Dynalink. It is the sole fallback.
    let suffix = calls(&e, "link.Single(String)", OUT, json!({"depth":0})).await;
    if rivo_toolchain::jdk::java_home().is_some_and(|h| h.join("jre/lib/ext/nashorn.jar").is_file())
    {
        let out = suffix?;
        assert!(
            out.starts_with("└─ + getMaximallySpecificSingleDynamicMethods(")
                && out.contains("nashorn.jar!/jdk/internal/dynalink/beans/MaximallySpecific.class"),
            "{out}"
        );
    } else {
        let err = suffix.unwrap_err().to_string();
        assert!(err.contains("No callable symbol found"), "{err}");
    }
    for name in ["link.Sub.Sub", "link.Sub.Sub()"] {
        let out = calls(&e, name, OUT, json!({"depth":1})).await?;
        assert!(
            out.starts_with("└─ + Sub()") && out.contains("link.Sub(String)"),
            "{out}"
        );
    }
    let typed = calls(
        &e,
        "link.Sub.Sub(java.lang.String)",
        OUT,
        json!({"depth":1}),
    )
    .await?;
    assert!(typed.contains("link.Parent(String)"), "{typed}");
    let err = calls(&e, "link.Sub.Sub(String)", OUT, json!({}))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("Ambiguous symbolFqn")
            && err.contains("symbolFqn: link.Sub()")
            && err.contains("Sub(String text) of class link.Sub"),
        "{err}"
    );
    Ok(())
}

#[tokio::test]
async fn strict_incoming_initializers_are_fields_and_implicit_constructors_omit_them() -> Result<()>
{
    let (root, e) = project()?;
    let incoming = calls(&e, "link.Single.Single(String)", IN, json!({"depth":2})).await?;
    assert!(
        incoming.contains(r#"└─ item [filePath="Runner.java", treePath=["link.Maker.item"]]"#),
        "{incoming}"
    );
    assert!(!incoming.contains("link.Maker.other"), "{incoming}");
    let outgoing = calls(&e, "link.Maker", OUT, json!({"depth":1})).await?;
    assert!(!outgoing.contains("link.Single"), "{outgoing}");
    let enhanced = Engine::new(
        &[root.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let outgoing = calls(&enhanced, "link.Maker", OUT, json!({"depth":1})).await?;
    assert!(outgoing.contains("link.Single(String)"), "{outgoing}");
    Ok(())
}

#[tokio::test]
async fn classes_implementing_sdk_interfaces_delegate_to_their_real_base_constructor() -> Result<()>
{
    if !rivo_toolchain::jdk::java_home().is_some_and(|h| h.join("bin/javac").is_file()) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Resources.java"),
        r#"package hierarchy;
class Connection implements AutoCloseable { public void close() {} }
class Job implements Runnable { public void run() {} }
class Local extends Missing implements AutoCloseable { public void close() {} }
class Resources {
    void open() { try (Connection value = new Connection()) {} }
    void queue() { new Job(); }
    void unknown() { new Local(); }
}
"#,
    )?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for (name, ty) in [("open", "Connection"), ("queue", "Job")] {
        let tree = calls(
            &e,
            &format!("hierarchy.Resources.{name}"),
            OUT,
            json!({"depth":2}),
        )
        .await?;
        let expected = format!(r#"treePath=["hierarchy.{ty}()","java.lang.Object()"]"#);
        assert!(
            tree.contains(&expected) && !tree.contains("close()"),
            "{tree}"
        );
    }
    let missing = calls(&e, "hierarchy.Resources.unknown", OUT, json!({"depth":2})).await?;
    assert!(
        missing.contains("Local()") && !missing.contains("Object()"),
        "{missing}"
    );
    Ok(())
}
