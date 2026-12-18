//! Public build and launch behavior on a Java 8 project, including a file
//! with more than one runnable class and non-standard resource directories.
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

const PATH: &str = "src/sample/Several.java";

fn fixture() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for folder in [".idea", "src/sample", "assets", "testdata"] {
        fs::create_dir_all(root.join(folder))?;
    }
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><module filepath="$PROJECT_DIR$/sample.iml"/></project>"#,
    )?;
    fs::write(
        root.join("sample.iml"),
        r#"<module type="JAVA_MODULE">
<component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_1_8">
    <content url="file://$MODULE_DIR$">
        <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/>
        <sourceFolder url="file://$MODULE_DIR$/assets" type="java-resource"/>
        <sourceFolder url="file://$MODULE_DIR$/testdata" type="java-test-resource"/>
    </content>
</component></module>"#,
    )?;
    fs::write(
        root.join(PATH),
        r#"package sample;

class First {
    public static void main(String[] args) { System.out.println("first"); }
    private int x;
}

class Second {
    int y;
    public static void main(String[] args) { System.out.println("second"); }
}
"#,
    )?;
    fs::write(root.join("assets/message.txt"), "hello")?;
    fs::write(root.join("testdata/hidden.txt"), "test only")?;
    let engine = Engine::new(
        &[root.to_owned()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    Ok((dir, engine))
}

async fn run(e: &Arc<Engine>, args: Value) -> Result<Value> {
    e.call("execute_run_configuration", args, Default::default())
        .await
}

#[tokio::test]
async fn resolve_class_in_context_and_preserve_output_shape() -> Result<()> {
    let (_root, engine) = fixture()?;
    let actions = engine
        .call(
            "get_run_configurations",
            json!({"filePath":PATH}),
            Default::default(),
        )
        .await?;
    assert!(
        actions["runPoints"][0]["description"]
            .as_str()
            .unwrap()
            .starts_with("Run 'First.main()'")
    );
    assert_eq!(actions["runPoints"][2]["elementText"], "sample.Second");
    for (line, value) in [
        (1, "first"),
        (4, "first"),
        (5, "first"),
        (7, "first"),
        (8, "second"),
        (9, "second"),
        (11, "second"),
    ] {
        assert_eq!(
            run(&engine, json!({"filePath":PATH,"line":line})).await?,
            json!({"output":format!("{value}\n"),"exitCode":0}),
            "at {line}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn launch_input_errors_and_file_bounds_match_the_strict_wire_protocol() -> Result<()> {
    let (_root, e) = fixture()?;
    for (input, message) in [
        (
            json!({}),
            "Pass either configurationName or filePath + line.",
        ),
        (
            json!({"filePath":PATH}),
            "Pass both filePath and line together, or use configurationName.",
        ),
        (
            json!({"configurationName":"Missing"}),
            "Run configuration with name 'Missing' not found.",
        ),
        (
            json!({"configurationName":"x","line":1}),
            "Pass either configurationName or filePath + line, but not both.",
        ),
        (
            json!({"filePath":PATH,"line":0}),
            "Line number must be >= 1, got: 0",
        ),
        (
            json!({"filePath":PATH,"line":-1}),
            "Line number must be >= 1, got: -1",
        ),
        (
            json!({"filePath":PATH,"line":12}),
            "No code element found at src/sample/Several.java:12",
        ),
        (
            json!({"filePath":PATH,"line":22}),
            "Line 22 is out of range (file has 12 lines)",
        ),
        (
            json!({"filePath":"src/Missing.java","line":2}),
            "File not found: src/Missing.java",
        ),
        (
            json!({"filePath":"assets/message.txt","line":1}),
            "No run configuration could be created from assets/message.txt:1. Use get_run_configurations with filePath to find valid run locations.",
        ),
    ] {
        assert_eq!(
            run(&e, input.clone()).await.unwrap_err().to_string(),
            message,
            "{input}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn full_log_handle_is_returned_at_the_utf16_limit_or_for_a_background_run() -> Result<()> {
    let (dir, e) = fixture()?;
    let file = "src/sample/Logger.java";
    fs::write(
        dir.path().join(file),
        r#"package sample;
public class Logger {
    public static void main(String[] args) throws Exception {
        StringBuilder b = new StringBuilder();
        for (int i=0;i<Integer.parseInt(args[0]);i++) b.append(args[1]);
        System.out.print(b);
    }
}"#,
    )?;
    for (arg, value, cut) in [
        (9999, "a", false),
        (10000, "b", true),
        (10001, "x", true),
        (5001, "🌏", true),
    ] {
        let out = run(
            &e,
            json!({"filePath":file, "line":3,"programArguments":format!("{arg} {value}")}),
        )
        .await?;
        assert_eq!(out["exitCode"], 0);
        if cut {
            let path = out["fullOutputPath"].as_str().unwrap();
            assert_eq!(fs::read_to_string(path)?, value.repeat(arg));
            assert_eq!(
                out["output"],
                format!(
                    "{}<truncated>",
                    value.repeat(10000 / value.encode_utf16().count())
                )
            );
        } else {
            assert_eq!(out, json!({"exitCode":0,"output":value.repeat(arg)}));
        }
    }
    let background = run(
        &e,
        json!({"filePath":file,"line":3,"programArguments":"1 a","waitForExit":false}),
    )
    .await?;
    assert!(background["fullOutputPath"].is_string());
    assert!(background.get("exitCode").is_none());
    Ok(())
}

#[tokio::test]
async fn selected_directory_and_idea_assets_are_independent_from_unrelated_compiler_errors()
-> Result<()> {
    let (dir, e) = fixture()?;
    fs::write(
        dir.path().join("src/sample/Broken.java"),
        "class Broken { int x = false; }",
    )?;
    fs::create_dir(dir.path().join("src/app"))?;
    let start = dir.path().join("src/app/Load.java");
    fs::write(
        &start,
        r#"package app;
public class Load {
    public static void main(String[] args) throws Exception {
        if (Load.class.getResource("/hidden.txt") != null) throw new AssertionError();
        try (java.io.InputStream in = Load.class.getResourceAsStream("/message.txt")) {
            System.out.print((char)in.read());
        }
    }
}"#,
    )?;
    let build = |names: Value| {
        e.call(
            "build_project",
            json!({"filesToRebuild":names}),
            Default::default(),
        )
    };
    for files in [
        json!(["assets/message.txt"]),
        json!(["assets", "src/app"]),
        json!(["src/app/Load.java", "assets/message.txt"]),
    ] {
        assert_eq!(build(files).await?, json!({"isSuccess":true,"problems":[]}));
    }
    assert_eq!(build(json!(["src/sample"])).await?["isSuccess"], false);
    let canonical_dir = rivo_core::canonical_path(dir.path())?;
    assert_eq!(
        build(json!(["missing.java"]))
            .await
            .unwrap_err()
            .to_string(),
        format!(
            "File not found: {}",
            canonical_dir.join("missing.java").display()
        )
    );
    assert!(build(json!(["../"])).await.is_err());
    fs::write(dir.path().join("src/sample/Broken.java"), "class Broken {}")?;
    let launch = || run(&e, json!({"filePath":"src/app/Load.java","line":3}));
    assert_eq!(launch().await?, json!({"exitCode":0,"output":"h"}));
    fs::write(dir.path().join("assets/message.txt"), "Ada")?;
    assert_eq!(launch().await?, json!({"exitCode":0,"output":"A"}));
    Ok(())
}

#[tokio::test]
async fn strict_compiler_messages_use_document_offsets_while_enhanced_uses_source_positions()
-> Result<()> {
    let (dir, e) = fixture()?;
    let file = "src/sample/Value.java";
    let source = dir.path().join(file);
    let body = |expression: &str| {
        format!(
            "package sample;\npublic class Value {{\n    public int get() {{ return {expression}; }}\n}}\n"
        )
    };
    fs::write(&source, body("\"wrong\""))?;
    let make = |engine: &Arc<Engine>| {
        let engine = Arc::clone(engine);
        async move {
            engine
                .call(
                    "build_project",
                    json!({"filesToRebuild":[file]}),
                    Default::default(),
                )
                .await
        }
    };
    let report = make(&e).await?;
    let message = "incompatible types: java.lang.String cannot be converted to int";
    assert_eq!(
        report,
        json!({"isSuccess":false,"problems":[{
            "kind":"ERROR","message":message,"group":"Other Messages","description":format!("java: {message}"),
            "file":file,"line":2,"column":30
        }]})
    );
    let native = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            enhanced: true,
            ..Default::default()
        },
    )?;
    let extended = make(&native).await?;
    assert_eq!(extended["problems"][0]["line"], 3);
    assert_eq!(extended["problems"][0]["column"], 31);
    fs::write(&source, body("new Unknown()"))?;
    let unknown = make(&e).await?;
    let p = &unknown["problems"][0];
    assert_eq!(p["message"], "cannot find symbol class Unknown", "{p}");
    assert_eq!(
        p["description"],
        "java: cannot find symbol\n  symbol:   class Unknown\n  location: class sample.Value"
    );
    assert_eq!(p["line"], 2);
    assert_eq!(p["column"], 34);
    Ok(())
}

#[tokio::test]
async fn failed_launch_includes_compiler_context_and_never_starts_the_process() -> Result<()> {
    let (root, e) = fixture()?;
    let path = root.path().join("src/sample/Value.java");
    fs::write(
        &path,
        "package sample;\nclass Value {\n    int n = noSuchVariable;\n}\n",
    )?;
    let failure = run(&e, json!({"filePath":PATH,"line":4}))
        .await
        .unwrap_err()
        .to_string();
    let canonical_path = rivo_core::canonical_path(&path)?;
    assert_eq!(
        failure,
        format!(
            "Execution failed: {}:3: java: cannot find symbol\n  symbol:   variable noSuchVariable\n  location: class sample.Value\nThe process did not start. The runner did not provide a failure reason.",
            canonical_path.display()
        )
    );
    Ok(())
}

#[tokio::test]
async fn program_arguments_use_the_same_quote_rules_as_direct_launch() -> Result<()> {
    let (root, e) = fixture()?;
    let file = "src/sample/Args.java";
    fs::write(
        root.path().join(file),
        r#"package sample;
class Args {
    public static void main(String[] args) { System.out.print(String.join("|", args)); }
}"#,
    )?;
    let result = run(
        &e,
        json!({"filePath":file,"line":3,
        "programArguments":r#"first 'a b' "" "one two" "tail without quote"#}),
    )
    .await?;
    assert_eq!(result["output"], "first|'a|b'||one two|tail without quote");
    Ok(())
}

#[tokio::test]
async fn spring_boot_application_auto_discovers_configuration_and_omits_main_element_text()
-> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("App.java"),
        r#"package demo;
@interface SpringBootApplication {}
@SpringBootApplication
public class App {
    public static void main(String[] args) {}
}
"#,
    )?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let project_cfgs = engine
        .call("get_run_configurations", json!({}), Default::default())
        .await?;
    assert_eq!(
        project_cfgs,
        json!({"configurations":[{"name":"App","description":"Spring Boot Application","supportsDynamicLaunchOverrides":true}]})
    );
    let points = engine
        .call(
            "get_run_configurations",
            json!({"filePath":"App.java"}),
            Default::default(),
        )
        .await?;
    let rows = points["runPoints"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{points}");
    assert_eq!(rows[0]["elementText"], "demo.App");
    assert!(rows[1].get("elementText").is_none(), "{points}");
    Ok(())
}
