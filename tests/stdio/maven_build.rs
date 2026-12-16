//! Public stdio boundary with an isolated local repository and a real JDK.
use super::Client;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn save(root: &Path, file: &str, contents: &str) -> Result<()> {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, contents)?;
    Ok(())
}

fn pom(name: &str, deps: &[(&str, &str)], extra: &str) -> String {
    let dependencies = deps.iter().map(|(n,scope)| format!(
        "<dependency><groupId>lab</groupId><artifactId>{n}</artifactId><version>1</version><scope>{scope}</scope></dependency>"
    )).collect::<String>();
    format!(
        "<project><modelVersion>4.0.0</modelVersion><groupId>lab</groupId><artifactId>{name}</artifactId><version>1</version>
        <properties><java.version>1.8</java.version></properties><dependencies>{dependencies}</dependencies>{extra}</project>"
    )
}

fn fixture(root: &Path, jdk: &Path) -> Result<(PathBuf, Client)> {
    let workspace = root.join("app");
    let repository = root.join("repo");
    save(
        &workspace,
        "pom.xml",
        &pom(
            "root",
            &[],
            "<packaging>pom</packaging><modules><module>other</module><module>shared</module><module>app</module></modules>",
        ),
    )?;
    save(&workspace, "other/pom.xml", &pom("other", &[], ""))?;
    save(
        &workspace,
        "shared/pom.xml",
        &pom("shared", &[("Api", "compile")], ""),
    )?;
    save(
        &workspace,
        "app/pom.xml",
        &pom(
            "app",
            &[
                ("shared", "compile"),
                ("Provided", "provided"),
                ("Run", "runtime"),
                ("OnlyTest", "test"),
            ],
            "",
        ),
    )?;
    save(
        &workspace,
        "shared/src/main/java/local/Shared.java",
        "package local; public class Shared { public String text() { return new ext.Api().text(); } }",
    )?;
    save(
        &workspace,
        "other/src/main/java/other/Forbidden.java",
        "package other; public class Forbidden {}",
    )?;
    save(
        &workspace,
        "app/src/test/java/check/TestHelper.java",
        "package check; public class TestHelper {}",
    )?;
    let mut javac = Command::new(jdk.join("bin/javac"));
    javac.current_dir(root).args(["-d", "."]);
    let classes = ["Api", "Provided", "OnlyTest", "Run"];
    for name in classes {
        let file = format!("{name}.java");
        save(
            root,
            &file,
            &format!(
                "package ext; public class {name} {{ public String text() {{ return \"{name}\"; }} }}"
            ),
        )?;
        javac.arg(file);
    }
    ensure!(javac.status()?.success(), "fixture javac failed");
    for name in classes {
        let folder = repository.join("lab").join(name).join("1");
        save(&folder, &format!("{name}-1.pom"), &pom(name, &[], ""))?;
        let jar = Command::new(jdk.join("bin/jar"))
            .current_dir(root)
            .arg("cf")
            .arg(folder.join(format!("{name}-1.jar")))
            .arg(format!("ext/{name}.class"))
            .status()?;
        ensure!(jar.success(), "fixture jar failed");
    }
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rivo"));
    cmd.env("RIVO_MAVEN_REPO", &repository)
        .env("RIVO_JAVA_HOME", jdk)
        .env("RIVO_CACHE_DIR", root.join("cache"));
    let client = Client::start(&workspace, &["--profile", "development"], cmd)?;
    Ok((workspace, client))
}

fn invoke(mcp: &mut Client, id: i32, tool: &str, input: Value) -> Result<Value> {
    let out = mcp.call(id, tool, input)?;
    ensure!(out["isError"] != true, "{out}");
    let text = out["content"][0]["text"]
        .as_str()
        .context("missing result")?;
    Ok(serde_json::from_str(text)?)
}

#[test]
fn selected_compilation_respects_maven_source_sets_and_reactor_visibility() -> Result<()> {
    let Some(jdk) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let (root, mut mcp) = fixture(tmp.path(), Path::new(&jdk))?;
    save(&root, "mvnw", "#!/bin/sh\ntouch called\nexit 1\n")?;
    let main = "app/src/main/java/demo/App.java";
    let test = "app/src/test/java/demo/Spec.java";
    save(
        &root,
        main,
        "package demo; public class App { local.Shared shared; ext.Api api; ext.Provided compile; }",
    )?;
    save(
        &root,
        test,
        "package demo; class Spec { App app; ext.OnlyTest tests; ext.Run run; check.TestHelper helper; }",
    )?;
    let compile = |mcp: &mut Client, id: i32, files: Vec<&str>| {
        invoke(mcp, id, "build_project", json!({"filesToRebuild":files}))
    };
    let ok = compile(&mut mcp, 2, vec![main])?;
    assert_eq!(ok["isSuccess"], true, "{ok}");
    let ok = compile(&mut mcp, 3, vec![main, test])?;
    assert_eq!(ok["isSuccess"], true, "{ok}");
    for (n, invalid) in [
        "other.Forbidden",
        "ext.Run",
        "ext.OnlyTest",
        "check.TestHelper",
    ]
    .iter()
    .enumerate()
    {
        save(
            &root,
            main,
            &format!("package demo; public class App {{ {invalid} bad; }}"),
        )?;
        let bad = compile(&mut mcp, 4 + n as i32, vec![test, main])?;
        assert_eq!(bad["isSuccess"], false, "{invalid} leaked into compilation");
        assert_eq!(bad["problems"][0]["file"], main, "{bad}");
    }
    assert!(!root.join("called").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn main_launch_uses_just_its_runtime_dependencies_and_reactor_outputs() -> Result<()> {
    let Some(jdk) = std::env::var_os("JAVA_HOME") else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let (root, mut mcp) = fixture(tmp.path(), Path::new(&jdk))?;
    let main = "app/src/main/java/demo/App.java";
    save(
        &root,
        main,
        r#"package demo;
public class App {
  public static void main(String[] args) throws Exception {
    Class.forName("ext.Run");
    for (String s : new String[] {"other.Forbidden", "ext.OnlyTest", "ext.Provided"}) {
        try { Class.forName(s); throw new AssertionError(s); } catch (ClassNotFoundException expected) {}
    }
    System.out.println("runtime-" + new local.Shared().text());
  }
}"#,
    )?;
    save(
        &root,
        ".run/Example.run.xml",
        r#"<component name="ProjectRunConfigurationManager"><configuration name="Example" type="Application"><option name="MAIN_CLASS_NAME" value="demo.App"/><module name="app"/></configuration></component>"#,
    )?;
    save(
        &root,
        "mvnw",
        r#"#!/bin/sh
set -eu
echo "$@" >> invocations
case "$*" in
    *test-compile*) ;;
    *) echo '[ERROR] unexpected plugin invocation'; exit 2;;
esac
api="$PWD/../repo/lab/Api/1/Api-1.jar"
for module in app shared other; do mkdir -p "$module/target/classes"; done
"$JAVA_HOME/bin/javac" -cp "$api" -d shared/target/classes shared/src/main/java/local/Shared.java
"$JAVA_HOME/bin/javac" -d other/target/classes other/src/main/java/other/Forbidden.java
"$JAVA_HOME/bin/javac" -cp "$api:shared/target/classes" -d app/target/classes app/src/main/java/demo/App.java
"#,
    )?;
    for (id, launch) in [
        (2, json!({"filePath":main,"line":3})),
        (3, json!({"configurationName":"Example"})),
    ] {
        let out = invoke(&mut mcp, id, "execute_run_configuration", launch)?;
        assert_eq!(out["exitCode"], 0, "{out}");
        assert!(
            out["output"].as_str().unwrap().contains("runtime-Api"),
            "{out}"
        );
    }
    assert_eq!(
        fs::read_to_string(root.join("invocations"))?
            .lines()
            .count(),
        2
    );
    Ok(())
}
