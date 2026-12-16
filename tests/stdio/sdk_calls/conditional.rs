//! javac removes the disabled branch. Its references are still navigable in src.zip.
use super::{Path, Result, fixture, fs, incoming};

pub(super) const SIGNALS: &str = r#"package sample;
class Signals {
    static void emit(int code) {}
    static void accept(int code) {}
    static void emit(String value) {}
}
class Observer {
    static final boolean ENABLED = false;
    Observer(int n) { if (ENABLED) Signals.accept(1); }
    Observer(String s) {}
    class Nested { Nested(int n) { if (ENABLED) Signals.accept(2); } }
    void trace() { if (ENABLED) Signals.emit(1); }
    void mixed() {
        Signals.emit(2);
        if (ENABLED) { Signals.emit(3); Signals.emit(4); }
    }
    void live(boolean flag) { if (flag) Signals.emit(5); }
    void entry() { trace(); }
    void other() { if (ENABLED) Signals.emit("other"); }
    void shadow(Another a) { if (ENABLED) a.emit(6); }
    void literal() { String s = "if (ENABLED) Signals.emit(7)"; }
    // void comment() { if (ENABLED) Signals.emit(8); }
}
class Another { void emit(int code) {} }
"#;

pub(super) const INHERITED: &str = r#"package sample;
class Inherited extends Middle {
    void inherited() { if (TRACE) Signals.accept(3); }
}
"#;

#[test]
fn conditional_sdk_calls_have_binary_identity_and_source_usage_counts() -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install("First")?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(app.join("Main.java"), "class Main {}")?;
    let start = || sdk.start(&app);
    let target = "sample.Signals.emit(int)";
    let mut client = start()?;
    let tree = incoming(&mut client, 2, target, &[])?;
    assert!(tree.contains(" trace() [filePath="), "{tree}");
    assert!(tree.contains(" mixed() [3 usages"), "{tree}");
    assert!(tree.contains(" live(boolean) [filePath="), "{tree}");
    assert_eq!(
        tree.matches("src.zip!/sample/Signals.java").count(),
        4,
        "{tree}"
    );
    assert_eq!(tree.matches("treePath=[\"").count(), 3, "{tree}");
    assert_eq!(incoming(&mut client, 3, target, &[])?, tree);
    let caches = dir.path().join("cache/sdk-source-calls-v1");
    let cache = fs::read_dir(&caches)?
        .next()
        .expect("source caller cache")?
        .path();
    let stamp = fs::metadata(&cache)?.modified()?;
    let data = fs::read(&cache)?;
    assert!(!String::from_utf8_lossy(&data).contains("ENABLED"));
    assert_eq!(incoming(&mut start()?, 2, target, &[])?, tree);
    assert_eq!(fs::metadata(&cache)?.modified()?, stamp);
    fs::write(&cache, b"truncated")?;
    assert_eq!(incoming(&mut start()?, 2, target, &[])?, tree);
    assert!(fs::metadata(&cache)?.len() > 64);
    let sub = incoming(&mut client, 4, target, &["sample.Observer.trace()"])?;
    assert!(sub.contains("sample.Observer.entry()"), "{sub}");
    let other = incoming(&mut client, 5, "sample.Signals.emit(String)", &[])?;
    assert!(other.contains("sample.Observer.other()"), "{other}");
    assert_eq!(other.matches("treePath=[\"").count(), 1, "{other}");

    let constructors = incoming(&mut client, 6, "sample.Signals.accept", &[])?;
    for name in [
        "sample.Observer(int)",
        "sample.Observer.Nested(int)",
        "sample.Inherited.inherited()",
    ] {
        assert!(constructors.contains(name), "{constructors}");
    }
    assert_eq!(
        constructors.matches("treePath=[\"").count(),
        3,
        "{constructors}"
    );
    fs::write(
        dir.path().join("First/source/sample/Signals.java"),
        SIGNALS.replace("if (ENABLED) Signals.emit(1);", "/* disabled */"),
    )?;
    sdk.attach("First", "sourceOnly")?;
    let changed = incoming(&mut start()?, 2, target, &[])?;
    assert!(!changed.contains("trace()"), "{changed}");
    assert!(changed.contains(" mixed() [3 usages"), "{changed}");
    assert_eq!(fs::read_dir(caches)?.count(), 1);
    fs::remove_file(sdk.home.join("src.zip"))?;
    let compiled = incoming(&mut start()?, 2, target, &[])?;
    assert!(compiled.contains(" mixed() [filePath="), "{compiled}");
    assert!(!compiled.contains("trace()"), "{compiled}");
    Ok(())
}

const CONDITIONAL: &str = r#"package sample;
class Events {
    static void record(int code) {}
    static void record(String id) {}
}
class Monitor {
    void off() { if (false) Events.record(0); }
    void guard(boolean enabled) {
        if (false && enabled) {
            Events.record(1);
            Events.record(2);
        }
    }
    void inner() { if (false) Events.record("other"); }
    void ignored() { String text = "if (false) Events.record(7)"; }
    // void fake() { if(false) Events.record(8); }
    void entry() { off(); }
}
"#;

#[test]
fn literal_and_qualified_conditions_recover_only_bound_calls() -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install_source(
        "Config.java",
        "package sample; class Config { static final boolean ENABLED=false, SILENT=true; }",
    )?;
    sdk.install_source("Events.java", CONDITIONAL)?;
    sdk.install_source(
        "Reporter.java",
        r#"package sample;
class Reporter {
    void external() { if (Config.ENABLED) Events.record(3); }
    void mixed() { Events.record(4); if (Config.ENABLED) Events.record(5); }
    void negative() { if (!Config.SILENT) Events.record(6); }
}"#,
    )?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(app.join("Main.java"), "class Main {}")?;
    let mut client = sdk.start(&app)?;
    let target = "sample.Events.record(int)";
    let root = incoming(&mut client, 2, target, &[])?;
    for part in [
        "off() [filePath",
        "guard(boolean) [2 usages",
        "external() [filePath",
        "mixed() [2 usages",
        "negative() [filePath",
    ] {
        assert!(root.contains(part), "{part}\n{root}");
    }
    assert_eq!(root.matches("treePath=[\"").count(), 5, "{root}");
    let other = incoming(&mut client, 3, "sample.Events.record(String)", &[])?;
    assert!(other.contains("sample.Monitor.inner()"), "{other}");
    assert_eq!(other.matches("treePath=[\"").count(), 1, "{other}");
    let mut restarted = sdk.start(&app)?;
    assert_eq!(incoming(&mut restarted, 2, target, &[])?, root);
    let entry = incoming(&mut restarted, 3, target, &["sample.Monitor.off()"])?;
    assert!(entry.contains("sample.Monitor.entry()"), "{entry}");
    Ok(())
}
