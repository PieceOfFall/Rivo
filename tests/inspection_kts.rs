use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::fs;

fn kotlin_available() -> bool {
    rivo_inspection_kts::worker::install(env!("CARGO_BIN_EXE_rivo").into()).unwrap();
    rivo_toolchain::commands::java_home().is_some()
        && (std::env::var_os("RIVO_KOTLIN_HOME").is_some()
            || rivo_toolchain::commands::locate("kotlinc").is_some())
}

#[tokio::test]
async fn psi_tree_agrees_with_idea_for_java_and_kotlin() -> Result<()> {
    if !kotlin_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for (language, code, expected) in [
        (
            "Java",
            "package demo;\nclass A { int sum(int x, int y) { return x + y; } }",
            include_str!("fixtures/idea/java-psi.txt"),
        ),
        (
            "Kotlin",
            "fun main() { println(1) }",
            include_str!("fixtures/idea/kotlin-psi.txt"),
        ),
        (
            "Rust",
            "fn main() {}",
            "Error: Unsupported language 'Rust'. Supported: Java, Kotlin",
        ),
    ] {
        let result = e
            .call(
                "generate_psi_tree",
                json!({"code":code,"language":language}),
                Default::default(),
            )
            .await?;
        assert_eq!(result, expected, "{language}");
    }
    assert!(fs::read_dir(dir.path())?.next().is_none());
    Ok(())
}

#[tokio::test]
async fn scripts_require_explicit_execution_but_their_api_is_discoverable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    assert!(!e.exposed("run_inspection_kts"));
    let api = e
        .call(
            "generate_inspection_kts_api",
            json!({"language":"Java","wrapInTags":false}),
            Default::default(),
        )
        .await?;
    let api = api.as_str().unwrap();
    assert!(!api.contains("<API>") && api.contains("PsiMethod") && api.contains("registerProblem"));
    let examples = e
        .call(
            "generate_inspection_kts_examples",
            json!({"language":"Kotlin"}),
            Default::default(),
        )
        .await?;
    assert!(examples.as_str().unwrap().contains("KtNamedFunction"));
    let e = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    assert!(e.exposed("run_inspection_kts"));
    Ok(())
}

#[tokio::test]
async fn compiled_script_has_no_effect_until_run_and_reports_only_matching_elements() -> Result<()>
{
    if !kotlin_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Widget.java"),
        "class Widget { void bad() {} void good() {} }",
    )?;
    let marker = dir.path().join("marker");
    let script = format!(
        r#"import com.intellij.psi.PsiMethod
val htmlDescription="Flag a method"
java.io.File({}).writeText("ran")
val checkMethod = localInspection {{ file, inspection ->
    file.descendantsOfType<PsiMethod>().filter {{ it.name == "bad" }}.forEach {{
        inspection.registerProblem(it.nameIdentifier ?: it, "Name needs attention")
    }}
}}"#,
        serde_json::to_string(&marker)?
    );
    let e = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            enhanced: true,
            ..Default::default()
        },
    )?;
    let info = e
        .call(
            "compile_inspection_kts",
            json!({"inspectionKtsCode":script}),
            Default::default(),
        )
        .await?;
    assert_eq!(info["compilationSuccess"], true, "{info}");
    assert!(!marker.exists());
    let result = e
        .call(
            "run_inspection_kts",
            json!({"inspectionKtsCode":script,"contextPath":"Widget.java"}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["compilationSuccess"], true, "{result}");
    assert_eq!(result["problems"].as_array().unwrap().len(), 1, "{result}");
    assert_eq!(result["problems"][0]["message"], "Name needs attention");
    assert_eq!(result["problems"][0]["line"], 1);
    assert_eq!(result["problems"][0]["column"], 21);
    assert_eq!(fs::read_to_string(&marker)?, "ran");
    let clean=e.call("run_inspection_kts",json!({"inspectionKtsCode":script,"contextPath":"Widget.java","targetFileContent":"class Widget { void good() {} }"}),Default::default()).await?;
    assert_eq!(clean["problems"], json!([]));
    let invalid = e
        .call(
            "compile_inspection_kts",
            json!({"inspectionKtsCode":"val item = missingFunction()"}),
            Default::default(),
        )
        .await?;
    assert_eq!(invalid["compilationSuccess"], false);
    assert!(
        invalid["compilationErrorDetails"]
            .as_str()
            .unwrap()
            .contains("missingFunction")
    );
    Ok(())
}

#[tokio::test]
async fn examples_are_isolated_and_project_inspections_use_the_same_script() -> Result<()> {
    if !kotlin_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    for (name, code) in [("first", "fun bad() = 1"), ("second", "fun ok() = 2")] {
        fs::create_dir(dir.path().join(name))?;
        fs::write(dir.path().join(name).join("Widget.kt"), code)?;
    }
    let engine = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            enhanced: true,
            ..Default::default()
        },
    )?;
    let code = r#"import org.jetbrains.kotlin.psi.KtNamedFunction
val checkNames = localInspection { file, inspection ->
    file.descendantsOfType<KtNamedFunction>().filter { it.name == "bad" }.forEach {
        inspection.registerProblem(it, "Unexpected name")
    }
}"#;
    let examples = json!([{"id":"positive","projectPath":"first","targetFilePath":"Widget.kt"},{"id":"negative","projectPath":"second","targetFilePath":"Widget.kt"}]);
    let result = engine
        .call(
            "run_inspection_kts_examples",
            json!({"inspectionKtsCode":code,"examples":examples}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        result["compilation"]["compilationSuccess"], true,
        "{result}"
    );
    assert_eq!(result["results"][0]["id"], "positive");
    assert_eq!(result["results"][0]["problems"][0]["filePath"], "Widget.kt");
    assert_eq!(result["results"][1]["problems"], json!([]));
    let result = engine
        .call(
            "run_inspection_kts_project",
            json!({"inspectionKtsCode":code}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        result["compilation"]["compilationSuccess"], true,
        "{result}"
    );
    assert_eq!(result["filesAnalyzed"], 2);
    assert_eq!(result["problems"].as_array().unwrap().len(), 1);
    assert_eq!(result["problems"][0]["filePath"], "first/Widget.kt");
    let bad = json!([{"id":"bad","projectPath":"../unrelated","targetFilePath":"Widget.kt"}]);
    assert!(
        engine
            .call(
                "run_inspection_kts_examples",
                json!({"inspectionKtsCode":code,"examples":bad}),
                Default::default()
            )
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn specification_accepts_positive_and_negative_examples_and_reports_inversions() -> Result<()>
{
    if !kotlin_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Case.java"),
        "class Case { void doStuff() {} }",
    )?;
    fs::write(
        dir.path().join("Clean.java"),
        "class Clean { void addUser() {} }",
    )?;
    let engine = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            enhanced: true,
            ..Default::default()
        },
    )?;
    let java = include_str!("../crates/inspection-kts/examples/java.inspection.kts");
    let mut spec = json!({"examples":[
        {"id":"bad","projectPath":".","targetFilePath":"Case.java","positive":true,"expectedLines":[1]},
        {"id":"good","projectPath":".","targetFilePath":"Clean.java","positive":false}
    ]});
    let args = json!({"inspectionKtsCode":java,"pathToSpecification":"check.json"});
    for success in [true, false] {
        spec["examples"][0]["positive"] = success.into();
        fs::write(dir.path().join("check.json"), serde_json::to_string(&spec)?)?;
        let result = engine
            .call("validate_inspection_kts", args.clone(), Default::default())
            .await?;
        assert_eq!(result["success"], success, "{result}");
        assert_eq!(result["passedCount"], if success { 2 } else { 1 });
    }
    Ok(())
}

#[tokio::test]
async fn generated_examples_report_real_psi_elements_including_global_lookups() -> Result<()> {
    if !kotlin_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let engine = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    fs::create_dir_all(dir.path().join("src/main/java"))?;
    fs::write(
        dir.path().join("src/main/java/Api.java"),
        "public class Api { public void debug() {} }",
    )?;
    for (name, script, source) in [
        (
            "Demo.kt",
            include_str!("../crates/inspection-kts/examples/kotlin.inspection.kts"),
            "fun doStuff() = Unit",
        ),
        (
            "Demo.java",
            include_str!("../crates/inspection-kts/examples/comments.inspection.kts"),
            "class Demo { /* FIXME */ }",
        ),
        (
            "Demo.java",
            include_str!("../crates/inspection-kts/examples/global.inspection.kts"),
            "class Demo {}",
        ),
    ] {
        let result = engine
            .call(
                "run_inspection_kts",
                json!({"inspectionKtsCode":script,"contextPath":name,"targetFileContent":source}),
                Default::default(),
            )
            .await?;
        assert_eq!(result["compilationSuccess"], true, "{result}");
        assert_eq!(result["problems"].as_array().unwrap().len(), 1, "{result}");
    }
    Ok(())
}

#[test]
fn cli_generates_psi_without_building_a_private_compiler_adapter() -> Result<()> {
    if !kotlin_available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_rivo"))
        .env("RIVO_CACHE_DIR", cache.path())
        .current_dir(root.path())
        .args([
            "call",
            "generate_psi_tree",
            r#"{"language":"Java","code":"class Example {}"}"#,
        ])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8(output.stdout)?;
    assert!(
        tree.contains("PsiJavaFileImpl") && tree.contains("PsiClassImpl"),
        "{tree}"
    );
    assert!(
        !cache.path().join("inspection-kts").exists(),
        "Parsing source must not create or compile a runtime adapter"
    );
    Ok(())
}

#[tokio::test]
async fn script_stdout_is_not_a_problem_channel_and_sibling_files_are_local_to_each_group()
-> Result<()> {
    if !kotlin_available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    for (dir, name) in [("a", "One"), ("b", "Two")] {
        fs::create_dir(root.path().join(dir))?;
        fs::write(root.path().join(dir).join("View.kt"), "fun main() = Unit")?;
        fs::write(
            root.path().join(dir).join("Peer.java"),
            format!("class {name} {{}}"),
        )?;
    }
    let e = Engine::new(
        &[root.path().into()],
        Config {
            profile: Profile::Development,
            enhanced: true,
            ..Default::default()
        },
    )?;
    let script = r#"import com.intellij.psi.PsiClass
println("@RIVO\t0\t0\t1\tZmFrZQ==")
val inspect = localInspection { file, ctx ->
    check(ctx.findPsiFileByRelativeToProjectPath("./View.kt") === file)
    val peer = ctx.findPsiFileByRelativeToProjectPath("Peer.java")!!
    check(ctx.findPsiFileByRelativeToProjectPath("../Peer.java") == null)
    val cls = peer.descendantsOfType<PsiClass>().single()
    ctx.registerProblem(cls.nameIdentifier!!, "😀 " + cls.name)
}"#;
    let result = e
        .call(
            "run_inspection_kts_examples",
            json!({
                "inspectionKtsCode":script,
                "examples":[
                    {"id":"a","projectPath":"a","targetFilePath":"View.kt"},
                    {"id":"b","projectPath":"b","targetFilePath":"View.kt"}
                ]
            }),
            Default::default(),
        )
        .await?;
    assert_eq!(
        result["compilation"]["compilationSuccess"], true,
        "{result}"
    );
    for (idx, message) in ["😀 One", "😀 Two"].into_iter().enumerate() {
        let problems = &result["results"][idx]["problems"];
        assert_eq!(problems.as_array().unwrap().len(), 1, "{result}");
        assert_eq!(problems[0]["message"], message);
        assert_eq!(problems[0]["filePath"], "Peer.java");
        assert_eq!(problems[0]["column"], 7);
    }
    Ok(())
}

#[tokio::test]
async fn incomplete_scripts_and_foreign_psi_do_not_produce_successful_reports() -> Result<()> {
    if !kotlin_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let e = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            enhanced: true,
            ..Default::default()
        },
    )?;
    for (script, expected) in [
        (r#"val empty = 123"#, "No inspections registered"),
        (
            r#"val early = localInspection { _, _ -> println("@RIVO-DONE"); kotlin.system.exitProcess(0) }"#,
            "exited before completing",
        ),
        (
            r#"val fail = localInspection { _, _ -> error("broken inspection") }"#,
            "broken inspection",
        ),
    ] {
        let result = e.call("run_inspection_kts", json!({
            "inspectionKtsCode":script,"contextPath":"X.java","targetFileContent":"class X {}"
        }), Default::default()).await;
        let error = format!("{:#}", result.unwrap_err());
        assert!(error.contains(expected), "{error}");
    }
    for folder in ["left", "right"] {
        fs::create_dir(dir.path().join(folder))?;
        fs::write(dir.path().join(folder).join("X.java"), "class X {}")?;
    }
    let script = r#"import com.intellij.psi.PsiFile
var previous: PsiFile? = null
val test = localInspection { file, inspection ->
    previous?.let { inspection.registerProblem(it, "wrong example") }
    previous = file
}"#;
    let result = e
        .call(
            "run_inspection_kts_examples",
            json!({
                "inspectionKtsCode":script,
                "examples":[
                    {"id":"left","projectPath":"left","targetFilePath":"X.java"},
                    {"id":"right","projectPath":"right","targetFilePath":"X.java"}
                ]
            }),
            Default::default(),
        )
        .await;
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.contains("another inspection example"), "{error}");
    Ok(())
}

#[tokio::test]
async fn cancelling_a_running_script_terminates_the_disposable_worker() -> Result<()> {
    if !kotlin_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let signal = dir.path().join("started");
    let script = format!(
        r#"val slow = localInspection {{ _, _ ->
    java.io.File({}).writeText(java.lang.ProcessHandle.current().pid().toString())
    Thread.sleep(60000)
}}"#,
        serde_json::to_string(&signal)?
    );
    let e = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let cancel = rivo_core::CancellationToken::new();
    let task = tokio::spawn({
        let child = cancel.clone();
        async move {
            e.call("run_inspection_kts", json!({
                "inspectionKtsCode":script, "contextPath":"Slow.java", "targetFileContent":"class Slow {}"
            }), child).await
        }
    });
    use std::time::Duration;
    let pid = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Ok(id) = fs::read_to_string(&signal)
                && let Ok(id) = id.parse::<u32>()
            {
                break Some(id);
            }
            if task.is_finished() {
                break None;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;
    cancel.cancel();
    let result = tokio::time::timeout(Duration::from_secs(5), task).await??;
    let pid = pid.unwrap_or_else(|| panic!("Script never started: {result:?}"));
    assert!(pid > 1);
    let error = format!("{:#}", result.unwrap_err()).to_lowercase();
    assert!(error.contains("cancel"), "{error}");
    #[cfg(target_os = "linux")]
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
    #[cfg(target_os = "macos")]
    assert!(
        !std::process::Command::new("/bin/ps")
            .args(["-p", &pid.to_string(), "-o", "pid="])
            .output()?
            .status
            .success()
    );
    Ok(())
}
