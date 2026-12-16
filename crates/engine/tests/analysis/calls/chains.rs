//! A base declaration may be visible through several independent Java
//! interfaces. A method declared by a sibling is not a possible receiver.
use super::{Config, Engine, IN, Result, calls, fs, json};

const SOURCE: &str = r#"package paths;
interface Base { void act(); }
interface Contract extends Base { void act(); }
interface Sibling extends Base {}
interface Extra { void act(); }
class Parent implements Contract { public void act() {} }
class Child extends Parent { public void act() { super.act(); } }
class Leaf extends Child { public void act() { super.act(); super.act(); } }
class Diamond implements Sibling, Contract { public void act() {} }
class Joint implements Contract, Extra { public void act() {} }
class Usage {
    void sibling(Sibling s) { s.act(); }
    void caller(Base b) { b.act(); }
    void child(Child c) { c.act(); }
    void bind(Child c) { Runnable r = c::act; }
    void leaf(Leaf l) { l.act(); l.act(); }
    void left(Diamond d) { d.act(); }
    void both(Joint j) { j.act(); }
    void mixed(Parent p, Child c, Leaf l, Base b) { p.act(); c.act(); l.act(); b.act(); }
}
"#;

#[tokio::test]
async fn direct_usages_are_counted_again_for_each_distinct_root_contract() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Usage.java"), SOURCE)?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for (ty, entries) in [
        (
            "Child",
            &[
                "child(Child) [2 usages,",
                "bind(Child) [2 usages,",
                "act() [4 usages,",
            ][..],
        ),
        (
            "Leaf",
            &[
                "leaf(Leaf) [4 usages,",
                "mixed(Parent, Child, Leaf, Base) [5 usages,",
            ],
        ),
        ("Diamond", &["left(Diamond) [2 usages,"]),
        ("Joint", &["both(Joint) [3 usages,"]),
    ] {
        let tree = calls(&e, &format!("paths.{ty}.act"), IN, json!({"depth":1})).await?;
        for entry in entries {
            assert!(tree.contains(entry), "{ty} {entry} {tree}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn a_sibling_receiver_only_dispatches_to_its_own_lineage() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Usage.java"), SOURCE)?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for ty in ["Base", "Diamond", "Contract", "Child", "Leaf", "Joint"] {
        let tree = calls(&e, &format!("paths.{ty}.act"), IN, json!({"depth":1})).await?;
        assert_eq!(
            tree.contains("sibling(Sibling)"),
            matches!(ty, "Base" | "Diamond"),
            "{ty} {tree}"
        );
        assert!(tree.contains("caller(Base)"), "{tree}");
    }
    Ok(())
}
