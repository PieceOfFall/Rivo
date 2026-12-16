//! Check reflective sites through a compiled SDK. No code in the SDK runs.
use super::{Path, Result, fixture, fs, incoming};

const LOOKUPS: &str = r#"package sample;
class Methods {
    public static void select(String token){}
    public static void select(int n){}
}
class OtherMethods {
    public static void select(String token){}
}
class Lookups {
    static {
        try {
            Class<?> selected=Class.forName("sample.Methods");
            Class<?> unrelated=Class.forName("sample.OtherMethods");
            selected.getMethod("select", new Class<?>[] { String.class });
            unrelated.getMethod("select", String.class);
        } catch (ReflectiveOperationException ex) { throw new AssertionError(ex); }
    }
    void direct() throws Exception {
        Class.forName("sample.Methods").getDeclaredMethod("select", int.class);
    }
    void computed(String type) throws Exception {
        Class<?> cls=Class.forName(type);
        cls.getMethod("select", String.class);
    }
    void branch(boolean flag) throws Exception {
        Class<?> cls=flag ? Class.forName("sample.Methods") : Class.forName("sample.OtherMethods");
        cls.getMethod("select", String.class);
    }
    void changed(boolean flag) throws Exception {
        Class<?> cls=Class.forName("sample.Methods");
        if(flag)cls=Class.forName("sample.OtherMethods");
        cls.getMethod("select", String.class);
    }
}
"#;

#[test]
fn class_for_name_lookups_need_a_unique_literal_receiver() -> Result<()> {
    let Some(home) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let sdk = fixture::Sdk::new(Path::new(&home), dir.path())?;
    sdk.install_source("Methods.java", LOOKUPS)?;
    let app = dir.path().join("app");
    fs::create_dir(&app)?;
    fs::write(app.join("Main.java"), "class Main {}")?;
    let mut client = sdk.start(&app)?;
    for (id, target, owner) in [
        (2, "sample.Methods.select(String)", "sample.Lookups"),
        (3, "sample.Methods.select(int)", "sample.Lookups.direct()"),
        (4, "sample.OtherMethods.select(String)", "sample.Lookups"),
    ] {
        let result = incoming(&mut client, id, target, &[])?;
        assert!(
            result.contains(&format!("treePath=[\"{owner}\"]")),
            "{result}"
        );
        assert!(
            !result.contains("usages") && result.matches("treePath=[\"").count() == 1,
            "{result}"
        );
        for excluded in ["computed(", "branch(", "changed("] {
            assert!(!result.contains(excluded), "{result}");
        }
    }
    Ok(())
}
