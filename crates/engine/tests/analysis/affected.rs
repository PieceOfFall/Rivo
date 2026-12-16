#![cfg(unix)]
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Arc};

const TOOL: &str = "run_affected_tests";
fn open(root: &Path, enhanced: bool, profile: Profile) -> Result<Arc<Engine>> {
    Engine::new(
        &[root.to_owned()],
        Config {
            enhanced,
            profile,
            ..Default::default()
        },
    )
}
fn fixture(root: &Path) -> Result<()> {
    fs::create_dir_all(root.join("src/test/java/app"))?;
    fs::write(
        root.join("pom.xml"),
        "<project><artifactId>app</artifactId></project>",
    )?;
    fs::write(
        root.join("src/test/java/app/Checks.java"),
        r#"
package app;
class Service {
  int add(){return 1;}
  int sub(){return 2;}
  int unused(){return 3;}
}
class Checks {
  @org.junit.Test public void checkAdd(){ new Service().add(); }
  @org.junit.Test public void checkSub(){ new Service().sub(); }
}
"#,
    )?;
    Ok(())
}
fn args() -> Value {
    json!({"symbolFqn":"app.Service.add()"})
}

#[tokio::test]
async fn only_the_selected_methods_run_and_the_report_must_be_fresh() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fixture(root)?;
    let wrapper = root.join("mvnw");
    fs::write(
        &wrapper,
        r#"#!/bin/sh
set -eu
printf '%s\n' "$@" > arguments
mkdir -p target/surefire-reports
cat >target/surefire-reports/TEST-app.Checks.xml <<'END'
<testsuite>
<properties><property name="exposed" value="internalCredential"/></properties>
<testcase classname="app.Checks" name="checkAdd" time="0.1"/>
<system-out>internalCredential</system-out>
</testsuite>
END
"#,
    )?;
    for engine in [
        open(root, false, Profile::Development)?,
        super::spring::open(root)?,
    ] {
        assert!(engine.call(TOOL, args(), Default::default()).await.is_err());
    }
    assert!(!root.join("arguments").exists());
    let e = open(root, true, Profile::Development)?;
    let ok = e.call(TOOL, args(), Default::default()).await?;
    let argv = fs::read_to_string(root.join("arguments"))?;
    assert!(
        argv.lines().any(|s| s == "-Dtest=app.Checks#checkAdd"),
        "{argv}"
    );
    assert!(!argv.contains("checkSub"));
    assert_eq!(ok["status"], "passed", "{ok}");
    assert_eq!(ok["executed"], 1);
    assert_eq!(ok["passed"], 1);
    assert_eq!(ok["cases"][0]["filePath"], "src/test/java/app/Checks.java");
    assert!(!ok.to_string().contains("internalCredential"));
    fs::write(&wrapper, "#!/bin/sh\nexit 0\n")?;
    let no_new = e.call(TOOL, args(), Default::default()).await?;
    assert_eq!(no_new["status"], "incomplete", "{no_new}");
    assert_eq!(no_new["executed"], 0);
    assert_eq!(no_new["missing"], json!(["app.Checks#checkAdd"]));
    Ok(())
}

#[tokio::test]
async fn no_fallback_to_a_full_suite_or_an_unreported_success() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fixture(root)?;
    fs::write(
        root.join("mvnw"),
        r#"#!/bin/sh
touch launched
mkdir -p target/surefire-reports
cat >target/surefire-reports/TEST-app.Checks.xml <<'END'
<testsuite>
<testcase classname="app.Checks" name="checkAdd()"><failure type="java.lang.AssertionError">at app.Checks.checkAdd(Checks.java:9)</failure></testcase>
<testcase classname="app.Checks" name="checkSub"><skipped/></testcase>
</testsuite>
END
exit 1
"#,
    )?;
    let e = open(root, true, Profile::Development)?;
    let empty = e
        .call(
            TOOL,
            json!({"symbolFqn":"app.Service.unused()"}),
            Default::default(),
        )
        .await?;
    assert_eq!(empty["status"], "noTests");
    for args in [
        json!({"symbolFqn":"app.Service.add()","maxNodes":1}),
        json!({"filePaths":["src/test/java/app/Checks.java"],"maxTests":1}),
        json!({"symbolFqn":"app.Service.add()","depth":0}),
    ] {
        assert!(e.call(TOOL, args, Default::default()).await.is_err());
    }
    assert!(!root.join("launched").exists());
    let r = e
        .call(
            TOOL,
            json!({"filePaths":["src/test/java/app/Checks.java"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(r["status"], "failed", "{r}");
    assert_eq!(r["executed"], 1);
    assert_eq!(r["failed"], 1);
    assert_eq!(r["skipped"], 1);
    assert_eq!(r["cases"][0]["failureType"], "java.lang.AssertionError");
    assert_eq!(r["cases"][0]["failureLine"], 9);
    Ok(())
}

#[tokio::test]
async fn nested_junit_classes_use_binary_names_in_the_owning_gradle_module() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let code = root.join("code/service/src/test/java/app");
    fs::create_dir_all(&code)?;
    fs::write(
        root.join("settings.gradle"),
        "include ':api:service'\nproject(':api:service').projectDir = file('code/service')\n",
    )?;
    fs::write(
        code.join("Spec.java"),
        r#"
package app;
class Spec{
    @org.junit.jupiter.api.Nested class Inner{
        @org.junit.jupiter.api.Test void runCase(){}
    }
}
"#,
    )?;
    fs::write(
        root.join("gradlew"),
        r#"#!/bin/sh
printf '%s\n' "$@" > arguments
dir=code/service/build/test-results/test
mkdir -p "$dir"
echo '<testsuite><testcase classname="app.Spec$Inner" name="runCase()"/></testsuite>' >"$dir/TEST-nested.xml"
"#,
    )?;
    let e = open(root, true, Profile::Development)?;
    let result = e
        .call(
            TOOL,
            json!({"filePaths":["code/service/src/test/java/app/Spec.java"]}),
            Default::default(),
        )
        .await?;
    let cmd = fs::read_to_string(root.join("arguments"))?;
    assert!(
        cmd.contains(":api:service:test\n--tests\napp.Spec$Inner.runCase\n"),
        "{cmd}"
    );
    assert_eq!(result["status"], "passed", "{result}");
    Ok(())
}
