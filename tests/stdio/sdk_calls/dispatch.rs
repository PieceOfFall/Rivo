//! Match the counts from the Java 8 declaration chains in tools/compat/calls.
use super::{Path, Result, fixture, fs, incoming};

pub(super) const DISPATCH: &str = r#"package sample;
interface Root { void act(); }
interface Intermediate extends Root { void act(); }
interface Additional { void act(); }
class Base implements Intermediate {
    public void act() {}
    void mixed(Base other) { act(); this.act(); other.act(); }
}
class Leaf extends Base {}
class OverrideChild extends Base {
    public void act() { super.act(); }
    void unqualified() { act(); this.act(); }
}
class Grandchild extends OverrideChild {}
class Many implements Intermediate, Additional { public void act() {} }
class Dispatch {
    void parent(Base b) { b.act(); }
    void inherited(Leaf l) { l.act(); }
    void child(OverrideChild c) { c.act(); }
    void grandchild(Grandchild g) { g.act(); }
    void many(Many m) { m.act(); }
    void through(Root x) { x.act(); }
    void unrelated() { new Independent().act(); }
}
class Independent { void act() {} }
"#;

#[test]
fn sdk_dispatch_counts_direct_references_once_per_root_contract() -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install("First")?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(app.join("Main.java"), "class Main {}")?;
    let mut client = sdk.start(&app)?;
    let base = incoming(&mut client, 2, "sample.Base.act", &[])?;
    for label in [
        "parent(Base) [2 usages",
        "inherited(Leaf) [2 usages",
        "act() [2 usages",
        "child(OverrideChild) [filePath=",
        "grandchild(Grandchild) [filePath=",
        "through(Root) [filePath=",
    ] {
        assert!(base.contains(label), "{label}\n{base}");
    }
    assert!(
        !base.contains("many(") && !base.contains("unrelated("),
        "{base}"
    );
    let child = incoming(&mut client, 3, "sample.OverrideChild.act", &[])?;
    assert!(!child.contains("sample.OverrideChild.act()"), "{child}");
    assert!(
        child.contains("grandchild(Grandchild) [2 usages"),
        "{child}"
    );
    let many = incoming(&mut client, 4, "sample.Many.act", &[])?;
    assert!(many.contains("many(Many) [3 usages"), "{many}");
    assert!(!many.contains("parent("), "{many}");
    let api = incoming(&mut client, 5, "sample.Intermediate.act", &[])?;
    assert!(api.contains("mixed(Base) [4 usages"), "{api}");
    assert!(api.contains("unqualified() [3 usages"), "{api}");
    assert!(api.contains("act() [filePath="), "{api}");
    assert!(base.contains("unqualified() [3 usages"), "{base}");
    assert!(base.contains("mixed(Base) [6 usages"), "{base}");
    assert_eq!(
        incoming(&mut sdk.start(&app)?, 2, "sample.Intermediate.act", &[])?,
        api
    );
    Ok(())
}

#[test]
fn a_bare_inherited_call_uses_the_base_declaration_in_other_branches() -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install_source(
        "Branches.java",
        include_str!("../../fixtures/navigation/siblings/Branches.java"),
    )?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(app.join("Main.java"), "class Main {}")?;
    let mut client = sdk.start(&app)?;
    let root = incoming(&mut client, 2, "sample.First.act", &[])?;
    for part in [
        "bare() [filePath",
        "implicit() [filePath",
        "left(First) [2 usages",
        "mixed(Second) [filePath",
        "own() [2 usages",
        "plain() [filePath",
        "through(Target) [filePath",
    ] {
        assert!(root.contains(part), "{part}\n{root}");
    }
    assert_eq!(root.matches("treePath=[\"").count(), 7, "{root}");
    for excluded in [
        "explicit(",
        "parent(",
        "peer(",
        "self(",
        "child(",
        "right(",
        "Unrelated",
    ] {
        assert!(!root.contains(excluded), "{root}");
    }
    let deeper = incoming(
        &mut sdk.start(&app)?,
        2,
        "sample.First.act",
        &["sample.Second.implicit()"],
    )?;
    assert!(deeper.contains("sample.Second.call()"), "{deeper}");
    let other = incoming(&mut client, 3, "sample.Unrelated.act", &[])?;
    assert!(
        !other.contains("implicit()") && !other.contains("bare()"),
        "{other}"
    );
    assert_eq!(other.matches("treePath=[\"").count(), 3, "{other}");
    Ok(())
}
