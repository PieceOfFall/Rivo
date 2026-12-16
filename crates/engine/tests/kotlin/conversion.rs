use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

mod idioms;
mod interop;

struct Fixture {
    root: tempfile::TempDir,
    engine: Arc<Engine>,
}
impl Fixture {
    fn new(kotlin: bool) -> Result<Self> {
        let root = tempfile::tempdir()?;
        fs::create_dir(root.path().join(".idea"))?;
        fs::create_dir_all(root.path().join("src/demo"))?;
        fs::write(
            root.path().join(".idea/modules.xml"),
            r#"<project><modules><module filepath="$PROJECT_DIR$/sample.iml"/></modules></project>"#,
        )?;
        let facet = if kotlin {
            r#"<component name="FacetManager"><facet type="kotlin-language" name="Kotlin"/></component>"#
        } else {
            ""
        };
        fs::write(
            root.path().join("sample.iml"),
            format!(
                r#"<module type="JAVA_MODULE"><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_1_8"><content url="file://$MODULE_DIR$"><sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/></content></component>{facet}</module>"#
            ),
        )?;
        let engine = Engine::new(
            &[root.path().into()],
            Config {
                profile: Profile::Development,
                ..Default::default()
            },
        )?;
        Ok(Self { root, engine })
    }
    fn put(&self, name: &str, data: &str) -> Result<()> {
        fs::write(self.root.path().join("src/demo").join(name), data)?;
        Ok(())
    }
    fn read(&self, name: &str) -> Result<String> {
        Ok(fs::read_to_string(
            self.root.path().join("src/demo").join(name),
        )?)
    }
    async fn convert(&self, args: Value) -> Result<Value> {
        self.engine
            .call("convert_java_to_kotlin", args, Default::default())
            .await
    }
}
fn compiler() -> bool {
    (rivo_toolchain::commands::kotlin_home()
        .ok()
        .flatten()
        .is_some()
        || rivo_toolchain::commands::locate("kotlinc").is_some())
        && rivo_toolchain::jdk::tools_home().is_ok()
}

#[tokio::test]
async fn conversion_checks_project_and_kotlin_configuration_before_edits() -> Result<()> {
    let f = Fixture::new(false)?;
    let original = "package demo;\npublic class Old {}\n";
    f.put("Old.java", original)?;
    f.put("Existing.kt", "package demo\nclass Existing\n")?;
    let read = Engine::new(&[f.root.path().into()], Config::default())?;
    assert!(!read.exposed("convert_java_to_kotlin"));
    for (files, msg) in [
        (json!([]), "No file paths provided."),
        (
            json!(["src/demo/Existing.kt"]),
            "Not a Java file: src/demo/Existing.kt",
        ),
        (json!(["x.java"]), "File not found: x.java"),
        (
            json!(["src/demo/Old.java"]),
            "Kotlin is not configured in module 'sample', so the converted code would not compile. Configure Kotlin for the module first, then run the conversion again.",
        ),
    ] {
        let error = f.convert(json!({"file_paths":files})).await.unwrap_err();
        assert_eq!(error.to_string(), msg);
    }
    assert_eq!(f.read("Old.java")?, original);
    assert!(
        f.convert(json!({"file_paths":["../Escape.java"]}))
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn reference_conversions_preserve_java8_callers_and_only_edit_resolved_getters() -> Result<()>
{
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    f.put("Convert.java","package demo;\npublic final class Convert {\n    public int triple(int value) {\n        return value * 3;\n    }\n}\n")?;
    f.put(
        "Legacy.java",
        r#"package demo;

public final class Legacy {
    private final String name;
    public Legacy(String name) {
        this.name = name;
    }
    public String getName() {
        return name;
    }
    public static int square(int n) {
        return n * n;
    }
}
"#,
    )?;
    f.put(
        "LegacyUse.java",
        r#"package demo;
class LegacyUse {
    public String info() {
        return new Legacy("hello").getName() + Legacy.square(3);
    }
}
"#,
    )?;
    let other = "package demo;\nclass Other { String getName(){return \"unrelated\";} String text(){return this.getName();} }\n";
    f.put("Other.java", other)?;
    let kt = "package demo\nfun use() = Legacy(\"ok\").name\n";
    f.put("Existing.kt", kt)?;
    let result = f
        .convert(json!({"file_paths":["src/demo/Convert.java","src/demo/Legacy.java"]}))
        .await?;
    assert_eq!(
        result,
        json!({"converted":[
        {"javaPath":"src/demo/Convert.java","kotlinPath":"src/demo/Convert.kt"},
        {"javaPath":"src/demo/Legacy.java","kotlinPath":"src/demo/Legacy.kt"}
    ],"errors":[],"externalUsageFiles":["src/demo/LegacyUse.java"]})
    );
    assert!(f.read("Convert.java").is_err() && f.read("Legacy.java").is_err());
    assert_eq!(
        f.read("Convert.kt")?.trim_end(),
        "package demo\n\nclass Convert {\n    fun triple(value: Int): Int {\n        return value * 3\n    }\n}"
    );
    assert_eq!(
        f.read("Legacy.kt")?.trim_end(),
        "package demo\n\nclass Legacy(@JvmField val name: String?) {\n    companion object {\n        @JvmStatic\n        fun square(n: Int): Int {\n            return n * n\n        }\n    }\n}"
    );
    assert!(
        f.read("LegacyUse.java")?
            .contains("new Legacy(\"hello\").name + Legacy.square(3)")
    );
    assert_eq!(f.read("Other.java")?, other);
    assert_eq!(f.read("Existing.kt")?, kt);
    let report = f
        .engine
        .call("build_project", json!({}), Default::default())
        .await?;
    assert_eq!(report["isSuccess"], true, "{report}");
    let classes = rivo_toolchain::output_dir(&rivo_core::Project::open(f.root.path())?)?;
    for name in ["Convert", "Legacy", "LegacyUse", "ExistingKt"] {
        assert_eq!(
            &fs::read(classes.join(format!("demo/{name}.class")))?[6..8],
            &[0, 52]
        );
    }
    Ok(())
}

#[tokio::test]
async fn mutable_bean_and_colliding_target_follow_the_reference() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    f.put("FreshBean.java","package demo; public class FreshBean { private int count; public int getCount(){return count;} public void setCount(int n){count=n;} }")?;
    f.put("FreshUse.java","package demo; class FreshUse { int run(FreshBean b){ b.setCount(12); return b.getCount(); } }")?;
    f.put(
        "FreshCollision.java",
        "package demo; public final class FreshCollision {}",
    )?;
    f.put("FreshCollision.kt", "package demo\nfun existing()=12\n")?;
    let result=f.convert(json!({"file_paths":["src/demo/FreshBean.java","src/demo/FreshCollision.java","src/demo/FreshCollision.java"]})).await?;
    assert_eq!(result["converted"].as_array().unwrap().len(), 2, "{result}");
    assert_eq!(
        result["converted"][1]["kotlinPath"],
        "src/demo/FreshCollision1.kt"
    );
    assert_eq!(
        result["externalUsageFiles"],
        json!(["src/demo/FreshUse.java"])
    );
    assert_eq!(
        f.read("FreshCollision.kt")?,
        "package demo\nfun existing()=12\n"
    );
    assert!(f.read("FreshBean.kt")?.contains("var count: Int = 0"));
    assert!(
        f.read("FreshUse.java")?
            .contains("b.count = 12; return b.count;")
    );
    Ok(())
}

#[tokio::test]
async fn java8_collections_loops_main_and_comments_survive_a_live_migration() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    f.put(
        "Labels.java",
        r#"package demo;
import java.util.ArrayList;
import java.util.List;
/** Example with a collection, loop and condition. */
public final class Labels {
    private static final int MAX = 3;
    public static List<String> labels(int count) {
        List<String> names = new ArrayList<>();
        for (int i=0; i<count; i++) {
            if (i>=MAX) break;
            names.add("n" + i);
        }
        return names;
    }
    public static void main(String[] args) {
        System.out.println(labels(5));
    }
}
"#,
    )?;
    let r = f
        .convert(json!({"file_paths":["src/demo/Labels.java"]}))
        .await?;
    assert_eq!(r["errors"], json!([]), "{r}");
    let text = f.read("Labels.kt")?;
    assert!(
        text.contains("/** Example with a collection, loop and condition. */"),
        "{text}"
    );
    fs::create_dir(f.root.path().join(".run"))?;
    fs::write(
        f.root.path().join(".run/Labels.run.xml"),
        r#"<component><configuration name="Labels" type="Application"><option name="MAIN_CLASS_NAME" value="demo.Labels"/></configuration></component>"#,
    )?;
    let report = f
        .engine
        .call(
            "execute_run_configuration",
            json!({"configurationName":"Labels"}),
            Default::default(),
        )
        .await?;
    assert_eq!(report["exitCode"], 0, "{report}");
    assert_eq!(report["output"].as_str().unwrap().trim(), "[n0, n1, n2]");
    Ok(())
}

#[tokio::test]
async fn failed_compilation_and_invalid_input_keep_original_java() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    let broken = "package demo; public class Broken { int bad(){return missingSymbol();} }";
    f.put("Broken.java", broken)?;
    let err = f
        .convert(json!({"file_paths":["src/demo/Broken.java"]}))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("No files changed"), "{err:#}");
    assert_eq!(f.read("Broken.java")?, broken);
    assert!(f.read("Broken.kt").is_err());
    let syntax = "package demo; public class Invalid { int x = ; }";
    f.put("Invalid.java", syntax)?;
    let result = f
        .convert(json!({"file_paths":["src/demo/Invalid.java"]}))
        .await?;
    assert_eq!(
        result["errors"][0]["javaPath"], "src/demo/Invalid.java",
        "{result}"
    );
    assert_eq!(f.read("Invalid.java")?, syntax);
    assert!(f.read("Invalid.kt").is_err());
    Ok(())
}

#[tokio::test]
async fn opt_out_keeps_external_getter_calls_and_preserves_java_string_behavior() -> Result<()> {
    if !compiler() {
        return Ok(());
    }
    let f = Fixture::new(true)?;
    f.put(
        "Text.java",
        r#"package demo;
public final class Text {
    private final String name;
    public Text(String name){this.name = name;}
    public String getName(){return name;}
    public static String trim(String value){
        if (value == null) return "none";
        return value.trim();
    }
    public static boolean same(String a, String b){return a == b;}
    public static int sum(int[] values) {
        int total = 0;
        for(int value: values) total += value;
        return total;
    }
}
"#,
    )?;
    let main = r#"package demo;
public class Check {
    public static void main(String[] args) {
        String value = "test";
        System.out.println(new Text("Ada").getName());
        System.out.println(Text.same(value, new String(value)) + "," + Text.same(value, value));
        System.out.println(Text.trim(null) + "|" + Text.trim("\u2003wide\u2003") + "|" + Text.trim(" \tst "));
        System.out.println(Text.sum(new int[]{1,2,3}));
    }
}
"#;
    f.put("Check.java", main)?;
    fs::create_dir(f.root.path().join(".run"))?;
    fs::write(
        f.root.path().join(".run/Check.run.xml"),
        r#"<component><configuration name="Check" type="Application"><option name="MAIN_CLASS_NAME" value="demo.Check"/></configuration></component>"#,
    )?;
    let run = || {
        f.engine.call(
            "execute_run_configuration",
            json!({"configurationName":"Check"}),
            Default::default(),
        )
    };
    let before = run().await?;
    assert_eq!(before["exitCode"], 0, "{before}");
    assert_eq!(
        before["output"],
        "Ada\nfalse,true\nnone|\u{2003}wide\u{2003}|st\n6\n"
    );
    let result = f
        .convert(json!({"file_paths":["src/demo/Text.java"],"fix_external_usages":false}))
        .await?;
    assert_eq!(result["errors"], json!([]), "{result}");
    assert!(result.get("externalUsageFiles").is_none());
    assert_eq!(f.read("Check.java")?, main);
    assert!(!f.read("Text.kt")?.contains("@JvmField"));
    let after = run().await?;
    assert_eq!(after["exitCode"], 0, "{after}");
    assert_eq!(after["output"], before["output"]);
    Ok(())
}

#[tokio::test]
async fn project_lock_rejects_a_second_conversion_then_releases_after_validation_errors()
-> Result<()> {
    let f = Fixture::new(false)?;
    let project = rivo_core::Project::open(f.root.path())?;
    let lock = fs::File::create(project.cache_dir()?.join("conversion.lock"))?;
    lock.try_lock()?;
    let empty = json!({"file_paths":[]});
    let message = f.convert(empty.clone()).await.unwrap_err().to_string();
    assert_eq!(
        message,
        "Another conversion is already active in this project"
    );
    lock.unlock()?;
    for _ in 0..4 {
        let error = f.convert(empty.clone()).await.unwrap_err();
        assert_eq!(error.to_string(), "No file paths provided.");
        lock.try_lock()?;
        lock.unlock()?;
    }
    Ok(())
}
