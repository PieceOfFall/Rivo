//! JPS compile and execution scopes can select different library contexts
//! even when the bytes and the physical class file are identical.
use super::{Config, Engine, Path, Result, annotations::compile, ensure, fs, json};

const CLIENT: &str = r#"import api.Mark;
import api.Value;
import static api.Value.make;
@Mark
class Use {
    Value choose(Value item) {
        Value local = new Value();
        item.next().next();
        local.count = item.count;
        Value.make().next();
        make().next();
        api.Value other = new api.Value();
        Value.Inner nested = new Value.Inner();
        return item;
    }
}
"#;

fn archive(root: &Path, jdk: &Path) -> Result<()> {
    let sources = tempfile::tempdir()?;
    let value = sources.path().join("Value.java");
    let mark = sources.path().join("Mark.java");
    fs::write(&mark, "package api; public @interface Mark {}")?;
    fs::write(
        &value,
        r#"package api;
public class Value {
    public Value next() { return this; }
    public int count;
    public static Value make() { return new Value(); }
    public static class Inner {}
}"#,
    )?;
    compile(jdk, root, vec![value, mark])?;
    fs::copy(root.join("lib/api.jar"), root.join("lib/copy.jar"))?;
    Ok(())
}

fn project(root: &Path, shared: bool) -> Result<()> {
    fs::create_dir_all(root.join(".idea"))?;
    if shared {
        fs::create_dir_all(root.join(".idea/libraries"))?;
        fs::write(
            root.join(".idea/libraries/api.xml"),
            r#"<component name="libraryTable">
        <library name="api"><CLASSES><root url="jar://$PROJECT_DIR$/lib/api.jar!/" /></CLASSES></library>
        </component>"#,
        )?;
    }
    let library = |file: &str, attrs: &str| {
        if shared && file == "api" {
            format!(r#"<orderEntry type="library" name="api" level="project" {attrs} />"#)
        } else {
            format!(
                r#"<orderEntry type="module-library" {attrs}><library name="{file}">
            <CLASSES><root url="jar://$MODULE_DIR$/../lib/{file}.jar!/" /></CLASSES></library></orderEntry>"#
            )
        }
    };
    let edge = |name: &str, scope: &str| {
        format!(r#"<orderEntry type="module" module-name="{name}" scope="{scope}" />"#)
    };
    let base = edge("base", "COMPILE");
    let own = library("api", "");
    let mut modules = String::new();
    for (key, entries) in [
        ("base", own.clone()),
        ("published", library("api", r#"exported="""#)),
        ("relay", base.clone()),
        ("same", base.clone() + &own),
        ("first", own.clone() + &base),
        ("transit", edge("relay", "COMPILE") + &own),
        ("exposed", edge("published", "COMPILE") + &own),
        ("second", base + &library("copy", "")),
        ("provided", edge("base", "PROVIDED") + &own),
        ("testrange", edge("base", "TEST") + &own),
        ("testcode", edge("base", "TEST") + &own),
        ("runonly", library("copy", r#"scope="RUNTIME""#) + &own),
        (
            "compileonly",
            library("api", r#"scope="PROVIDED""#) + &library("copy", ""),
        ),
    ] {
        let dir = root.join(key);
        let source = dir.join("src").join(key);
        fs::create_dir_all(&source)?;
        let tests = key == "testcode";
        modules.push_str(&format!(
            r#"<module filepath="$PROJECT_DIR$/{key}/{key}.iml"/>"#
        ));
        fs::write(
            dir.join(format!("{key}.iml")),
            format!(
                r#"<module type="JAVA_MODULE"><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17">
            <content url="file://$MODULE_DIR$"><sourceFolder url="file://$MODULE_DIR$/src" isTestSource="{tests}"/></content>
            <orderEntry type="inheritedJdk"/><orderEntry type="sourceFolder" forTests="false"/>{entries}
            </component></module>"#
            ),
        )?;
        if matches!(key, "base" | "published" | "relay") {
            fs::write(
                source.join("Base.java"),
                format!("package {key}; public class Base {{}}"),
            )?;
        } else {
            fs::write(source.join("Use.java"), format!("package {key};\n{CLIENT}"))?;
        }
    }
    fs::write(
        root.join(".idea/modules.xml"),
        format!(
            r#"<project><component name="ProjectModuleManager"><modules>{modules}</modules></component></project>"#
        ),
    )?;
    Ok(())
}

#[tokio::test]
async fn runtime_class_identity_depends_on_declaration_order_scope_and_export() -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    for shared in [false, true] {
        let root = tempfile::tempdir()?;
        archive(root.path(), &jdk)?;
        project(root.path(), shared)?;
        let engine = Engine::new(&[root.path().into()], Config::default())?;
        for (key, runtime) in [
            ("first", None),
            ("exposed", None),
            ("compileonly", None),
            ("testrange", None),
            ("same", (!shared).then_some("base")),
            ("transit", (!shared).then_some("relay")),
            ("provided", (!shared).then_some("base")),
            ("testcode", (!shared).then_some("base")),
            ("second", Some("base")),
            ("runonly", Some("copy")),
        ] {
            let path = format!("{key}/src/{key}/Use.java");
            let out = engine
                .call(
                    "lint_files",
                    json!({"files":[path],"min_severity":"warning"}),
                    Default::default(),
                )
                .await?;
            let item = &out["items"][0];
            ensure!(
                item["filePath"] == path
                    && item["notAnalyzedReason"].is_null()
                    && item["timedOut"] != true,
                "{item}"
            );
            let mut got = Vec::new();
            for p in item["problems"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|p| p["inspectionId"] == "ClassOverriddenAtRuntime")
            {
                assert_eq!(p["severity"], "WARNING");
                got.push((
                    p["line"].as_u64().unwrap(),
                    p["column"].as_u64().unwrap(),
                    p["description"].as_str().unwrap().to_owned(),
                ));
            }
            let mut expected = Vec::new();
            if let Some(entry) = runtime {
                for (line, column) in [
                    (4, 15),
                    (5, 2),
                    (7, 5),
                    (7, 18),
                    (8, 9),
                    (8, 27),
                    (11, 9),
                    (13, 9),
                    (13, 31),
                    (14, 9),
                    (14, 34),
                ] {
                    let class = if line == 5 { "api.Mark" } else { "api.Value" };
                    expected.push((line,column,format!("Class '{class}' will be loaded from '{entry}' at runtime, which differs from compile-time resolution")));
                }
                for (line, column) in [(9, 14), (9, 21), (10, 15), (10, 28), (11, 22), (12, 16)] {
                    let member = if line == 10 { "count" } else { "next" };
                    expected.push((line,column,format!("Member '{member}' of class 'api.Value' may call a different implementation at runtime because the class will be loaded from '{entry}'")));
                }
            }
            expected.sort_unstable();
            got.sort_unstable();
            assert_eq!(got, expected, "module {key}, shared {shared}");
        }
    }
    Ok(())
}
