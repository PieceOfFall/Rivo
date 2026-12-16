//! Several source declarations are merged into <clinit> and into the
//! constructors by javac. Recover the owners without inventing call sites.
use super::{Path, Result, fixture, fs, incoming};

pub(super) const INITIALIZERS: &str =
    include_str!("../../fixtures/navigation/initializers/Factory.java");

#[test]
fn field_calls_belong_to_their_declarations_and_not_to_each_constructor_copy() -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install_source("Factory.java", INITIALIZERS)?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(app.join("Main.java"), "class Main {}")?;
    let target = "sample.Factory.take(int)";
    let mut client = sdk.start(&app)?;
    let tree = incoming(&mut client, 2, target, &[])?;
    for name in [
        "Example.COUNT",
        "Example.nested",
        "Example.lazy",
        "Example.item",
        "Example",
        "Example()",
        "Example(int)",
        "Example.regular()",
        "OnlyBlock",
    ] {
        let path = format!("treePath=[\"sample.{name}\"]");
        assert_eq!(tree.matches(&path).count(), 1, "{path} missing from {tree}");
    }
    assert_eq!(tree.matches("treePath=[\"").count(), 9, "{tree}");
    assert!(tree.contains(" nested [2 usages"), "{tree}");
    assert_eq!(tree.matches("[2 usages").count(), 2, "{tree}");
    assert_eq!(incoming(&mut sdk.start(&app)?, 2, target, &[])?, tree);
    let overload = incoming(&mut client, 3, "sample.Factory.take(String)", &[])?;
    assert!(overload.contains("sample.Example.wrong"), "{overload}");
    assert_eq!(overload.matches("treePath=[\"").count(), 1, "{overload}");
    fs::remove_file(sdk.home.join("src.zip"))?;
    let binary = incoming(&mut sdk.start(&app)?, 2, target, &[])?;
    assert!(!binary.contains("sample.Example.COUNT"), "{binary}");
    assert!(binary.contains("sample.OnlyBlock()"), "{binary}");
    Ok(())
}

pub(super) const UNITS: &str = r#"package sample;
class Clock {
    static int seconds(int n){return n;}
    static int seconds(String n){return 0;}
}
enum Units {
    MINUTE(Clock.seconds(60)), HOUR(Clock.seconds(3600)), OTHER(Clock.seconds("other"));
    private final int n;
    Units(int n) {this.n = n;}
}
interface Defaults {int LIMIT = Clock.seconds(1);}
"#;

#[test]
fn enum_constructors_and_interface_fields_keep_their_own_static_calls() -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install_source("Units.java", UNITS)?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(app.join("Main.java"), "class Main {}")?;
    let mut client = sdk.start(&app)?;
    let target = "sample.Clock.seconds(int)";
    let tree = incoming(&mut client, 2, target, &[])?;
    for name in [
        "sample.Units.MINUTE",
        "sample.Units.HOUR",
        "sample.Defaults.LIMIT",
    ] {
        assert!(tree.contains(name), "{tree}");
    }
    assert_eq!(tree.matches("treePath=[\"").count(), 3, "{tree}");
    let leaf = incoming(&mut client, 3, target, &["sample.Units.MINUTE"])?;
    assert!(
        leaf.contains(" MINUTE [filePath=")
            && leaf.contains(r#"treePath=["sample.Units.MINUTE"]"#)
            && leaf.lines().count() == 1,
        "{leaf}"
    );
    let other = incoming(&mut client, 4, "sample.Clock.seconds(String)", &[])?;
    assert!(other.contains("sample.Units.OTHER"), "{other}");
    assert_eq!(other.matches("treePath=[\"").count(), 1, "{other}");
    Ok(())
}

pub(super) const CATALOG: &str =
    include_str!("../../fixtures/navigation/initializers/Catalog.java");

#[test]
fn follow_sdk_field_paths_through_real_uses_after_a_restart() -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install_source("Catalog.java", CATALOG)?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(app.join("Main.java"), "class Main {}")?;
    let mut client = sdk.start(&app)?;
    let target = "sample.Origin.number(int)";
    let root = incoming(&mut client, 2, target, &[])?;
    assert!(
        root.contains("sample.Catalog.value") && root.contains("sample.Catalog.count"),
        "{root}"
    );
    let path = ["sample.Catalog.value"];
    let uses = incoming(&mut client, 3, target, &path)?;
    assert!(
        uses.contains(" sum() [2 usages") && uses.contains(" nested [2 usages"),
        "{uses}"
    );
    assert!(
        !uses.contains("unrelated") && !uses.contains("shadow("),
        "{uses}"
    );
    assert!(
        uses.contains("sample.Catalog.Reader.from(Catalog)"),
        "{uses}"
    );
    let second = incoming(
        &mut sdk.start(&app)?,
        2,
        target,
        &["sample.Catalog.value", "sample.Catalog.nested"],
    )?;
    assert!(
        second.contains("sample.Catalog.next()") && second.contains("sample.Other.read(Catalog)"),
        "{second}"
    );
    let from = incoming(&mut client, 4, target, &["sample.Catalog.count"])?;
    assert!(
        from.contains("sample.Catalog.getCount()") && from.contains("sample.Catalog.init"),
        "{from}"
    );
    assert!(!from.contains("sample.Catalog.sum()"), "{from}");
    Ok(())
}

const LOCAL: &str = r#"package sample;
class Items {
    static int make(int n){return n;}
    static int use(int x){return x;}
    static int items(){
        class Cursor {
            int slot=Items.make(1);
            int read(){return Items.use(slot);}
        }
        return new Cursor().read();
    }
}
"#;
#[test]
fn a_local_class_has_no_qualified_import_or_synthetic_constructor_in_the_tree() -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install_source("Items.java", LOCAL)?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(app.join("Main.java"), "class Main {}")?;
    let mut client = sdk.start(&app)?;
    let target = "sample.Items.make(int)";
    let tree = incoming(&mut client, 2, target, &[])?;
    assert!(tree.contains(r#"treePath=["Cursor.slot"]"#), "{tree}");
    assert!(
        !tree.contains("1Cursor") && !tree.contains("items.Cursor"),
        "{tree}"
    );
    let direct = incoming(&mut client, 3, "sample.Items.use(int)", &[])?;
    assert!(direct.contains(r#"treePath=["Cursor.read()"]"#), "{direct}");
    let reader = incoming(&mut client, 4, target, &["Cursor.slot"])?;
    assert!(
        reader.contains(r#"treePath=["Cursor.slot","Cursor.read()"]"#),
        "{reader}"
    );
    let deeper = incoming(
        &mut sdk.start(&app)?,
        2,
        target,
        &["Cursor.slot", "Cursor.read()"],
    )?;
    assert!(
        deeper.contains(r#"treePath=["Cursor.slot","Cursor.read()","sample.Items.items()"]"#),
        "{deeper}"
    );
    Ok(())
}
