//! Only class literal lookups which identify a real method are references.
//! A method lookup is not an outbound call to the method being looked up.
use super::{Config, Engine, IN, OUT, Result, calls, fs, json};

const LOOKUPS: &str = r#"package mirror;
import java.lang.reflect.Method;

class Store {
    public void load() {}
    public void load(int n) {}
    public void load(String key) {}
    public void load(String key, int n) {}
    public void load(String[] keys) {}
    public static int total() { return 1; }
    private void hidden() {}
}
class View extends Store {}
class Other { public void load() {} }
class Calls {
    static final String NAME = "load";
    Method simple() throws Exception { return Store.class.getMethod("load"); }
    Method empty() throws Exception { return Store.class.getMethod("load", new Class<?>[0]); }
    Method array() throws Exception { return Store.class.getMethod("load", new Class[] {}); }
    Method intType() throws Exception { return Store.class.getMethod("load", Integer.TYPE); }
    Method number() throws Exception { return Store.class.getMethod("load", int.class); }
    Method text() throws Exception { return Store.class.getMethod("load", String.class); }
    Method both() throws Exception {
        return Store.class.getMethod("load", new Class[] {String.class, int.class});
    }
    Method keys() throws Exception { return Store.class.getMethod("load", String[].class); }
    Method viaView() throws Exception { return View.class.getMethod("load"); }
    Method foreign() throws Exception { return Other.class.getMethod("load"); }
    Method constant() throws Exception { return Store.class.getMethod(NAME); }
    Method notPublic() throws Exception { return Store.class.getMethod("hidden"); }
    Method dynamic(Class<?> type) throws Exception { return type.getMethod("load"); }
    Method noSuch() throws Exception { return Store.class.getMethod("load", boolean.class); }
    Method shared() throws Exception { return Store.class.getMethod("total"); }
    void twice() throws Exception { Store.class.getMethod("load"); Store.class.getMethod("load"); }
    void explicit(Store store) { store.load(); }
}
"#;

#[tokio::test]
async fn literal_class_lookups_preserve_parameter_types_and_declaring_class() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Calls.java"), LOOKUPS)?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for (target, names) in [
        (
            "Store.load()",
            &[
                "simple()",
                "array()",
                "viaView()",
                "twice()",
                "explicit(Store)",
            ][..],
        ),
        ("Store.load(int)", &["intType()", "number()"]),
        ("Store.load(String)", &["text()"]),
        ("Store.load(String, int)", &["both()"]),
        ("Store.load(String[])", &["keys()"]),
        ("Store.total", &["shared()"]),
        ("Other.load", &["foreign()"]),
        ("Store.hidden", &[]),
    ] {
        let tree = calls(&engine, &format!("mirror.{target}"), IN, json!({"depth":1})).await?;
        for name in names {
            assert!(
                tree.contains(&format!("mirror.Calls.{name}")),
                "{target} {name} {tree}"
            );
        }
        if target == "Store.load()" {
            assert!(tree.contains("twice() [2 usages,"), "{tree}");
        }
        for name in ["constant", "dynamic", "noSuch", "notPublic"] {
            assert!(
                !tree.contains(&format!("mirror.Calls.{name}(")),
                "{target} {tree}"
            );
        }
        if target != "Store.load()" {
            assert!(!tree.contains("mirror.Calls.viaView()"), "{tree}");
        }
        if target != "Other.load" {
            assert!(!tree.contains("mirror.Calls.foreign()"), "{tree}");
        }
    }
    let out = calls(&engine, "mirror.Calls.simple", OUT, json!({"depth":1})).await?;
    assert!(!out.contains("mirror.Store.load("), "{out}");
    Ok(())
}

const TARGETS: &str = r#"package clue;
import java.lang.reflect.Method;
class Target {
    public void ready() {}
    public void takes(int n) {}
    private void hidden() {}
}
class Other { public void ready() {} }
class Client {
    Method literal() throws Exception { return Target.class.getMethod("ready"); }
    Method known() throws Exception { return Class.forName("clue.Target").getMethod("ready"); }
    Method indirect() throws Exception {
        Class<?> value = Target.class;
        int unrelated = 0;
        return value.getMethod("ready");
    }
    Method replaced(boolean check) throws Exception {
        Class<?> value = Target.class;
        if (check) value = Other.class;
        return value.getMethod("ready");
    }
    Method runtime(String type) throws Exception { return Class.forName(type).getMethod("ready"); }
    Method hidden() throws Exception { return Target.class.getDeclaredMethod("hidden"); }
    Method selected() throws Exception { return Target.class.getMethod("takes", int.class); }
    Method mismatch() throws Exception { return Target.class.getMethod("takes", Boolean.class); }
    Method supplied(Class<?>[] types) throws Exception { return Target.class.getMethod("takes", types); }
    Method inaccessible() throws Exception { return Target.class.getMethod("hidden"); }
}
"#;

#[tokio::test]
async fn strict_class_lookups_include_known_names_and_stable_receivers_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Client.java"), TARGETS)?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let tree = calls(&engine, "clue.Target.ready", IN, json!({"depth":1})).await?;
    for name in ["literal", "known", "indirect"] {
        assert!(tree.contains(&format!("clue.Client.{name}()")), "{tree}");
    }
    assert!(
        !tree.contains("replaced(") && !tree.contains("runtime("),
        "{tree}"
    );
    let loose = calls(&engine, "clue.Target.takes", IN, json!({"depth":1})).await?;
    assert!(
        loose.contains("mismatch()") && loose.contains("supplied("),
        "{loose}"
    );
    Ok(())
}

#[tokio::test]
async fn enhanced_lookups_require_matching_erasure_and_runtime_visibility() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Client.java"), TARGETS)?;
    let engine = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    for (target, expected) in [("takes", "selected"), ("hidden", "hidden")] {
        let tree = engine
            .call(
                "get_call_hierarchy",
                json!({
                    "symbolFqn":format!("clue.Target.{target}"),"analysisKind":IN,"depth":1
                }),
                Default::default(),
            )
            .await?;
        let kids = tree["children"].as_array().unwrap();
        assert_eq!(kids.len(), 1, "{tree}");
        assert_eq!(
            kids[0]["symbol"],
            format!("clue.Client.{expected}()"),
            "{tree}"
        );
    }
    Ok(())
}
