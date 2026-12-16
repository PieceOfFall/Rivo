//! Toolchain inspection must work even on untrusted projects with no JVM.
use anyhow::Result;
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn cli(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rivo"));
    cmd.env_clear()
        .env("HOME", root)
        .env("PATH", root.join("missing"))
        .env("TMPDIR", root)
        .env("RIVO_CACHE_DIR", root.join("cache"))
        .env("RIVO_TOKEN", "never-return-me")
        .arg("--root")
        .arg(root);
    cmd
}

fn report(mut cmd: Command) -> Result<Value> {
    let out = cmd.output()?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout)?;
    assert!(!v.to_string().contains("never-return-me"), "{v}");
    Ok(v)
}

#[test]
fn doctor_never_runs_project_wrappers_or_falls_back_from_an_invalid_jdk() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::write(
        root.join("pom.xml"),
        r#"<project><artifactId>app</artifactId><properties><java.version>1.8</java.version></properties></project>"#,
    )?;
    fs::write(
        root.join(if cfg!(windows) { "mvnw.cmd" } else { "mvnw" }),
        "echo touched > wrapper-ran",
    )?;
    let mut cmd = cli(root);
    cmd.env("RIVO_JAVA_HOME", root.join("absent")).arg("doctor");
    let v = report(cmd)?;
    assert_eq!(v["nativeAnalysis"], true);
    assert_eq!(v["projectJdk"]["status"], "invalid");
    assert_eq!(v["build"]["system"], "Maven");
    assert_eq!(v["build"]["launcher"], "wrapper");
    assert_eq!(v["build"]["javaTargets"], serde_json::json!([8]));
    assert_eq!(v["toolsJdk"]["status"], "missing");
    assert!(!root.join("wrapper-ran").exists());
    Ok(())
}

#[test]
fn declarations_distinguish_java8_project_api_from_gradle9_host_and_do_not_leak_paths() -> Result<()>
{
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::write(root.join("settings.gradle"), "rootProject.name='demo'")?;
    fs::write(
        root.join("build.gradle"),
        "plugins { id 'java' }\nsourceCompatibility = '1.8'",
    )?;
    fs::create_dir_all(root.join("gradle/wrapper"))?;
    fs::write(
        root.join("gradle/wrapper/gradle-wrapper.properties"),
        "distributionUrl=https://example.invalid/distributions/gradle-9.1.0-bin.zip",
    )?;
    fs::write(
        root.join(if cfg!(windows) {
            "gradlew.bat"
        } else {
            "gradlew"
        }),
        "exit 1",
    )?;
    let mut cmd = cli(root);
    for (key, release) in [
        ("RIVO_JAVA_HOME", "1.8.0_412"),
        ("RIVO_TOOLS_JAVA_HOME", "21.0.2"),
    ] {
        let home = root.join(key);
        fs::create_dir_all(home.join("bin"))?;
        fs::write(home.join("release"), format!("JAVA_VERSION=\"{release}\""))?;
        for tool in ["java", "javac", "jar", "javap"] {
            fs::write(
                home.join("bin")
                    .join(format!("{tool}{}", std::env::consts::EXE_SUFFIX)),
                b"",
            )?;
        }
        cmd.env(key, home);
    }
    cmd.args(["--enhanced", "call", "inspect_toolchains", "{}"]);
    let v = report(cmd)?;
    assert_eq!(v["projectJdk"]["major"], 8, "{v}");
    assert_eq!(v["toolsJdk"]["major"], 21);
    assert_eq!(v["build"]["gradleMajor"], 9);
    assert_eq!(v["build"]["hostJdk"], 21);
    assert_eq!(v["projectJdk"]["sdk8"], true);
    assert!(!v.to_string().contains(root.to_str().unwrap()));
    Ok(())
}

#[test]
fn java_8_api_checks_work_without_a_modern_tools_jdk_or_a_network() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = tmp.path();
    let source = r#"import java.util.List;
import java.util.stream.Stream;
class Offline {
    Object nine() { return List.of(1); }
    String eleven(String s) { return s.strip(); }
    Object sixteen(Stream<String> stream) { return stream.toList(); }
    Object twentyOne() { return Thread.ofVirtual(); }
    Object inherited(java.util.ArrayList<String> list) { return list.reversed(); }
    Object valid() { return java.util.Collections.emptyList(); }
    String valid(String s) { return s.trim(); }
    void valid(java.lang.reflect.Field f, java.lang.reflect.Method m) {
        f.setAccessible(true);
        m.setAccessible(false);
    }
}"#;
    fs::write(p.join("Offline.java"), source)?;
    fs::write(
        p.join("CharsetCalls.java"),
        include_str!("fixtures/jvm/CharsetCalls.java.txt"),
    )?;
    fs::write(
        p.join("Demo.kt"),
        "import java.util.List\nfun modern() = List.of(1)\n",
    )?;
    for (version, expected) in [
        ("1.8", vec![9, 11, 16, 21, 21]),
        ("11", vec![16, 21, 21]),
        ("21", vec![]),
    ] {
        fs::write(
            p.join("pom.xml"),
            format!(
                "<project><artifactId>offline</artifactId><properties><java.version>{version}</java.version></properties></project>"
            ),
        )?;
        for (file, releases) in [
            ("Offline.java", expected),
            (
                "CharsetCalls.java",
                if version == "1.8" {
                    vec![10, 10]
                } else {
                    vec![]
                },
            ),
            ("Demo.kt", if version == "1.8" { vec![9] } else { vec![] }),
        ] {
            let mut command = cli(p);
            let args = serde_json::json!({"filePath":file}).to_string();
            command.args(["--enhanced", "call", "get_file_problems", &args]);
            let result = report(command)?;
            let errors = result["errors"].as_array().unwrap();
            assert_eq!(errors.len(), releases.len(), "{version} {file} {result}");
            for (problem, release) in errors.iter().zip(releases) {
                assert!(
                    problem["description"]
                        .as_str()
                        .unwrap()
                        .contains(&format!("requires Java {release} ")),
                    "{problem}"
                );
            }
        }
    }
    Ok(())
}
