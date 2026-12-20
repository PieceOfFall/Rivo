//! A consumer sees only a JAR. No source attachment or application code execution.
use super::{Command, Config, Engine, Result, ensure, fs, json};
use std::path::{Path, PathBuf};

fn java_files(base: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            java_files(&entry.path(), files)?;
        } else if ty.is_file() && entry.path().extension().is_some_and(|s| s == "java") {
            files.push(entry.path());
        }
    }
    Ok(())
}

pub(super) fn fixture(jdk: &Path, root: &Path) -> Result<()> {
    let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut files = Vec::new();
    for folder in [
        "inspections/binary",
        "inspections/contracts/org",
        "inspections/type_use/org",
    ] {
        java_files(&input.join(folder), &mut files)?;
    }
    files.sort();
    let tmp = tempfile::tempdir()?;
    let controls = tmp.path().join("Controls.java");
    fs::write(
        &controls,
        r#"package api;
import org.jetbrains.annotations.Contract;
import java.lang.annotation.RetentionPolicy;
@interface Meta {
    Contract[] nested();
    RetentionPolicy flag();
    Class<?> target();
}
@interface Nullable {}
public class Controls {
    private int state;
    private static native void hidden(@org.jetbrains.annotations.NotNull String arg);
    @Meta(nested = {@Contract("null -> fail"), @Contract(pure=true)},
          flag = RetentionPolicy.RUNTIME, target = String.class)
    @Nullable public static native String shadow(String arg);
    @Meta(nested = {}, flag = RetentionPolicy.CLASS, target = Object.class)
    @org.jetbrains.annotations.Nullable public static native String real(String arg);
}
"#,
    )?;
    files.push(controls);
    compile(jdk, root, files)
}

pub(super) fn navigation(jdk: &Path, root: &Path, hidden: bool) -> Result<()> {
    let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let mut files = Vec::new();
    java_files(&input.join("navigation/annotations"), &mut files)?;
    if hidden {
        files.push(input.join("inspections/contracts/org/jetbrains/annotations/Contract.java"));
    }
    files.sort();
    compile(jdk, root, files)
}

pub(super) fn compile(jdk: &Path, root: &Path, files: Vec<PathBuf>) -> Result<()> {
    fs::create_dir_all(root.join("lib"))?;
    let tmp = tempfile::tempdir()?;
    let classes = tmp.path().join("classes");
    fs::create_dir(&classes)?;
    let mut cmd = Command::new(jdk.join("bin/javac"));
    if rivo_toolchain::jdk::major(jdk).is_some_and(|v| v > 8) {
        cmd.args(["--release", "8"]);
    }
    let out = cmd
        .args(["-proc:none", "-parameters", "-d"])
        .arg(&classes)
        .args(files)
        .output()?;
    ensure!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let archive = root.join("lib/api.jar");
    let out = Command::new(jdk.join("bin/jar"))
        .current_dir(&classes)
        .arg("cf")
        .arg(archive)
        .arg(".")
        .output()?;
    ensure!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(())
}

async fn inspect(client: &str, expected: &[(u64, &str)], extra: &[(u64, &str)]) -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    fixture(&jdk, root.path())?;
    fs::write(root.path().join("Client.java"), client)?;
    for enhanced in [false, true] {
        let engine = Engine::new(
            &[root.path().into()],
            Config {
                enhanced,
                ..Default::default()
            },
        )?;
        let out = engine
            .call(
                "lint_files",
                json!({"files":["Client.java"],"min_severity":"warning"}),
                Default::default(),
            )
            .await?;
        let item = &out["items"][0];
        ensure!(
            item["filePath"] == "Client.java"
                && item["notAnalyzedReason"].is_null()
                && item["timedOut"] != true,
            "{item}"
        );
        let rows = item["problems"].as_array().unwrap();
        let findings = rows
            .iter()
            .filter(|p| {
                matches!(
                    p["inspectionId"].as_str(),
                    Some(
                        "DataFlowIssue"
                            | "ConstantValue"
                            | "Deprecation"
                            | "IgnoreResultOfCall"
                            | "InstantiationOfUtilityClass"
                    )
                ) || p["severity"] == "ERROR"
            })
            .map(|p| {
                (
                    p["line"].as_u64().unwrap(),
                    p["description"].as_str().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        let mut want = expected.to_vec();
        if enhanced {
            want.extend_from_slice(extra);
        }
        want.sort_unstable_by_key(|(line, _)| *line);
        assert_eq!(findings, want, "enhanced={enhanced}");
    }
    Ok(())
}

const POSSIBLE: &str = "Method invocation 'length' may produce 'NullPointerException'";
const DEFINITE: &str = "Method invocation 'length' will produce 'NullPointerException'";
const REQUIRED: &str = "Passing 'null' argument to parameter annotated as non-null";

#[tokio::test]
async fn binary_nullable_required_and_literal_contracts_apply_to_selected_overloads() -> Result<()>
{
    inspect(
        r#"import api.Rules;
class Client {
    int lookup(String key){return Rules.lookup(key).length();}
    int safe(int n){return Rules.lookup(n).length();}
    int runtime(String key){return Rules.runtime(key).length();}
    void first(){ Rules.accept(null,"ok"); }
    void second(){ Rules.accept("ok",null); }
    void overload(){ Rules.accept(1,null); }
    void runtimeParam(){ Rules.both(null,"ok"); }
    int guard(String key){String s=Rules.lookup(key); Rules.present(s);return s.length();}
    int spring(String key){String s=Rules.lookup(key); Rules.required(s);return s.length();}
    int reverse(String key){String s=Rules.lookup(key); Rules.check(s==null,"x");return s.length();}
    int predicate(String key){String s=Rules.lookup(key); if(Rules.absent(s))return 0;return s.length();}
    int identity(){return Rules.copy(null).length();}
    int normal(){return Rules.normalize(null).length();}
}"#,
        &[
            (3,POSSIBLE), (5,POSSIBLE), (6,REQUIRED), (8,REQUIRED),
            (9,REQUIRED), (12,DEFINITE), (14,DEFINITE), (15,DEFINITE),
        ],
        &[],
    ).await
}

#[tokio::test]
async fn binary_type_paths_do_not_move_element_contracts_to_containers() -> Result<()> {
    inspect(
        r#"import api.Arrays;
class Client {
    int result(){return Arrays.value().length();}
    int pass(){return Arrays.text(null).length();}
    void accept(){ Arrays.accept(null); }
    void elements(){ Arrays.onlyComponents(null); }
    int generic(){return Arrays.items().size();}
    void genericInput(){Arrays.addAll(null);}
    int contents(){return Arrays.elements()[0].length();}
    int cells(){return Arrays.cells()[0][0].length();}
}"#,
        &[(3, POSSIBLE), (4, REQUIRED), (5, REQUIRED)],
        &[(9, POSSIBLE), (10, POSSIBLE)],
    )
    .await
}

#[tokio::test]
async fn binary_contract_flags_and_deprecation_preserve_overload_identity() -> Result<()> {
    inspect(
        r#"import api.Rules;
import api.Service;
class Client {
    void run(String s) {
        Rules.score(s);
        Rules.record(s);
        Rules.select(s);
        Service.find(s);
        Service.record(s);
        int value=Rules.old(s);
        value+=Rules.old(0);
        System.out.println(value);
        //noinspection deprecation
        Rules.simple();
    }
}"#,
        &[
            (5, "Result of 'Rules.score()' is ignored"),
            (7, "Result of 'Rules.select()' is ignored"),
            (8, "Result of 'Service.find()' is ignored"),
            (10, "'old(java.lang.String)' is deprecated"),
        ],
        &[],
    )
    .await
}

#[tokio::test]
async fn binary_class_field_and_generic_deprecation_follow_qualified_references() -> Result<()> {
    inspect(
        r#"class Client {
    int call(){ return api.Legacy.run(); }
    int create(){ return new api.Legacy().hashCode(); }
    int constant(){ return api.Rules.LEGACY; }
    String generic(String arg){ return api.Rules.instance(arg); }
    int many(String arg){ return api.Rules.extra("x",arg); }
    @SuppressWarnings("deprecation")
    void silent(){ api.Rules.mix("x",0); }
}"#,
        &[
            (2, "'api.Legacy' is deprecated"),
            (3, "Instantiation of utility class 'api.Legacy'"),
            (3, "'api.Legacy' is deprecated"),
            (4, "'LEGACY' is deprecated"),
            (5, "'instance(T)' is deprecated"),
            (6, "'extra(java.lang.String...)' is deprecated"),
        ],
        &[],
    )
    .await
}

#[tokio::test]
async fn binary_metadata_does_not_promote_nested_values_or_unrelated_annotations() -> Result<()> {
    inspect(
        r#"import api.Controls;
class Client {
    void ignored(){ Controls.shadow(null); }
    int userDefined(String s){ return Controls.shadow(s).length(); }
    int annotated(String s){ return Controls.real(s).length(); }
    int stateful(){ return new Controls().hashCode(); }
}"#,
        &[(5, POSSIBLE)],
        &[],
    )
    .await
}

#[tokio::test]
async fn compiled_meta_annotations_drive_entry_points_across_imports_and_qualified_uses()
-> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let input = tempfile::tempdir()?;
    let mut files = Vec::new();
    for (name, source) in [
        (
            "Testable",
            "package org.junit.platform.commons.annotation; public @interface Testable {}",
        ),
        (
            "Template",
            "package hooks; @org.junit.platform.commons.annotation.Testable public @interface Template {}",
        ),
        (
            "Exercise",
            "package hooks; @Template public @interface Exercise {}",
        ),
        (
            "Test",
            "package org.junit.jupiter.api; public @interface Test {}",
        ),
    ] {
        let path = input.path().join(format!("{name}.java"));
        fs::write(&path, source)?;
        files.push(path);
    }
    compile(&jdk, root.path(), files)?;
    fs::write(
        root.path().join("Client.java"),
        "import hooks.Exercise;
class Client {
    @Exercise void imported() {}
    @hooks.Template void qualified() {}
    @org.junit.jupiter.api.Test void unrelated() {}
    @Exercise private void hidden() {}
    @Exercise static void utility() {}
}",
    )?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let out = engine
        .call(
            "lint_files",
            json!({"files":["Client.java"],"min_severity":"warning"}),
            Default::default(),
        )
        .await?;
    let mut lines = out["items"][0]["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["inspectionId"] == "unused")
        .map(|r| r["line"].as_u64().unwrap())
        .collect::<Vec<_>>();
    lines.sort();
    assert_eq!(lines, [5, 6, 7], "{out}");
    Ok(())
}

mod spring;
