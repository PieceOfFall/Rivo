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

#[test]
fn project_overrides_use_sdk_receiver_types_before_counting_inherited_sites() -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install_source(
        "Family.java",
        include_str!("../../fixtures/navigation/call-sdk-views/Family.java"),
    )?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(
        app.join("Client.java"),
        include_str!("../../fixtures/navigation/call-sdk-views/Client.java"),
    )?;
    let mut client = sdk.start(&app)?;
    for (i, (class, expected, calls)) in [
        ("Fixed", "bare both branch many mid parent root rootParam self", 1),
        ("Open", "any bare base both branch generic many mid other parent root rootParam self throughThis wrong", 2),
        ("Via", "any branch generic many mid other root rootParam wrong", 2),
        ("Raw", "any bare base both branch generic many mid other parent root rootParam self throughThis wrong", 2),
        ("Fixed", "bare both branch many mid parent root rootParam self", 1)
    ].iter().enumerate() {
        let tree = incoming(&mut client, 2+i as i32, &format!("local.{class}.amount"), &[])?;
        let actual:Vec<_>=tree.lines().skip(1)
            .filter_map(|l| l.split_once('(')?.0.split_whitespace().last()).collect();
        assert_eq!(actual, expected.split_whitespace().collect::<Vec<_>>(), "{tree}");
        assert_eq!(tree.matches("2 usages").count(), *calls - 1, "{tree}");
        if *calls == 2 {
            assert!(tree.lines().any(|l| l.contains("many(") && l.contains("2 usages")), "{tree}");
        }
    }
    Ok(())
}

#[test]
fn inherited_class_methods_and_refined_interfaces_resolve_before_searching_sdk_roots() -> Result<()>
{
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install_source(
        "Tree.java",
        include_str!("../../fixtures/navigation/call-sdk-selection/Tree.java"),
    )?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(
        app.join("Client.java"),
        include_str!("../../fixtures/navigation/call-sdk-selection/Client.java"),
    )?;
    let mut client = sdk.start(&app)?;
    for (i, (class, expected)) in [
        ("local.Fixed", "base both combo parent plain root same"),
        ("local.Other", "combo*2 root side"),
        ("local.Via", "combo dual mid ok root typed"),
        ("local.Back", "combo mid revok root typed"),
        ("local.Through", "combo dual mid ok revok root typed"),
        (
            "local.Open",
            "base both*2 combo*2 explicitBase mid parent plain root same",
        ),
        (
            "sample.Tree.Mid",
            "bound*2 combo*3 dual*2 mid*2 ok*2 rev*2 revok*2 root typed*2",
        ),
    ]
    .iter()
    .enumerate()
    {
        let tree = incoming(&mut client, 2 + i as i32, &format!("{class}.amount"), &[])?;
        let actual: Vec<_> = tree
            .lines()
            .skip(1)
            .filter_map(|l| {
                let name = l.split_once('(')?.0.split_whitespace().last()?;
                let suffix = l
                    .split_once(" usages")
                    .and_then(|(start, _)| start.rsplit_once('['))
                    .map(|(_, count)| format!("*{count}"))
                    .unwrap_or_default();
                Some(format!("{name}{suffix}"))
            })
            .collect();
        assert_eq!(&actual.join(" "), expected, "{tree}");
    }
    Ok(())
}

#[test]
fn implicit_object_contracts_include_interface_redeclarations_but_skip_overloads() -> Result<()> {
    check_object_contracts(false)
}

#[test]
fn object_contracts_reach_the_same_qualifiers_in_attached_library_sources() -> Result<()> {
    check_object_contracts(true)
}

fn check_object_contracts(dependency: bool) -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    let app = dir.path().join("app");
    sdk.install_object(dependency.then_some(app.as_path()))?;
    let source = if dependency {
        app.join("src")
    } else {
        app.clone()
    };
    fs::create_dir_all(&source)?;
    fs::write(
        source.join("Client.java"),
        include_str!("../../fixtures/navigation/call-sdk-object/Client.java"),
    )?;
    let mut client = sdk.start(&app)?;
    let equals = "aaaBoth aaaImplicit aaaInline aaaOnly aaaReference aaaRepeated aaaVariable";
    for (i, (name, expected)) in [
        ("Bare.equals", equals),
        ("Bare.hashCode", "aaaHash"),
        ("Bare.toString", "aaaString"),
        ("Child.equals", equals),
        ("ReDeclare.equals", equals),
        ("ViaInterface.equals", equals),
        ("Overload.equals", ""),
        ("Overload.hashCode", ""),
        ("Overload.toString", ""),
    ]
    .iter()
    .enumerate()
    {
        let tree = incoming(&mut client, 2 + i as i32, &format!("check.{name}"), &[])?;
        let actual: Vec<_> = tree
            .lines()
            .skip(1)
            .filter_map(|l| l.split_once('(')?.0.split_whitespace().last())
            .collect();
        assert_eq!(&actual.join(" "), expected, "{name}: {tree}");
        if dependency && !expected.is_empty() {
            assert!(
                tree.contains("deps/api-sources.jar!/sample/Aaa.java"),
                "{tree}"
            );
        }
        assert_eq!(
            tree.matches("usages").count(),
            usize::from(*expected == equals),
            "{tree}"
        );
        if *expected == equals {
            assert!(tree.contains("aaaRepeated(Object) [2 usages"), "{tree}");
        }
    }
    Ok(())
}
