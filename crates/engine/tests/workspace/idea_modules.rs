//! Exercise the IDEA build and application path without Maven or Gradle.
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::fs;

#[tokio::test]
async fn idea_application_sees_declared_modules_but_not_tests_or_unrelated_outputs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let write = |name: &str, text: &str| -> Result<()> {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, text)?;
        Ok(())
    };
    write(
        ".idea/modules.xml",
        r#"<project><modules>
        <module filepath="$PROJECT_DIR$/app/app.iml"/>
        <module filepath="$PROJECT_DIR$/testkit/testkit.iml"/>
        <module filepath="$PROJECT_DIR$/base/base.iml"/>
    </modules></project>"#,
    )?;
    for (name, deps) in [
        (
            "app",
            r#"<orderEntry type="module" module-name="base"/>
                                    <orderEntry type="module" module-name="testkit" scope="TEST"/>"#,
        ),
        ("testkit", ""),
        ("base", ""),
    ] {
        write(
            &format!("{name}/{name}.iml"),
            &format!(
                r#"<module>
          <component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_1_8">
            <content url="file://$MODULE_DIR$">
                <sourceFolder url="file://$MODULE_DIR$/code" isTestSource="false"/>
                <sourceFolder url="file://$MODULE_DIR$/tests" isTestSource="true"/>
                <sourceFolder url="file://$MODULE_DIR$/assets" type="java-resource"/>
                <excludeFolder url="file://$MODULE_DIR$/code/excluded"/>
            </content>
            {deps}
          </component></module>"#
            ),
        )?;
    }
    write(
        "base/code/sample/Lib.java",
        "package sample; public class Lib {public static int value() {return 8;}}",
    )?;
    write("base/assets/base.txt", "api")?;
    write("testkit/assets/helper.txt", "test")?;
    write(
        "testkit/code/tools/Helper.java",
        "package tools; public class Helper {}",
    )?;
    write(
        "app/tests/Check.java",
        "class Check {tools.Helper helper; int num = Entry.num();}",
    )?;
    let source = r#"class Entry {
    static int num() {return sample.Lib.value();}
    public static void main(String[] args) {
        System.out.print(num());
        for (String path : new String[]{"base.txt","tools/Helper.class","Check.class","helper.txt"}) {
            System.out.print(":"+ (Entry.class.getClassLoader().getResource(path)!=null));
        }
    }
}"#;
    write("app/code/Entry.java", source)?;
    let e = Engine::new(
        &[root.to_owned()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let launch = || {
        e.call(
            "execute_run_configuration",
            json!({"filePath":"app/code/Entry.java","line":3}),
            Default::default(),
        )
    };
    let full = e
        .call("build_project", json!({}), Default::default())
        .await?;
    assert_eq!(full["isSuccess"], true, "{full}");
    let first = launch().await?;
    assert_eq!(first["output"], "8:true:false:false:false", "{first}");
    write("app/code/excluded/Bad.java", "class Bad { wrong }")?;
    write("app/tests/Check.java", "class Check { invalid }")?;
    let reread = launch().await?;
    assert_eq!(reread["output"], first["output"], "{reread}");
    let failed = e
        .call("build_project", json!({}), Default::default())
        .await?;
    assert_eq!(failed["isSuccess"], false, "{failed}");
    assert_eq!(
        failed["problems"][0]["file"], "app/tests/Check.java",
        "{failed}"
    );
    write(
        "app/code/Entry.java",
        &source.replace("class Entry {", "class Entry { tools.Helper leaked;"),
    )?;
    let broken = e
        .call(
            "build_project",
            json!({"filesToRebuild":["app/code/Entry.java"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(broken["isSuccess"], false, "{broken}");
    assert_eq!(
        broken["problems"][0]["file"], "app/code/Entry.java",
        "{broken}"
    );
    Ok(())
}

#[tokio::test]
async fn local_libraries_keep_project_and_maven_roots_confined_and_report_missing_entries()
-> Result<()> {
    let parent = tempfile::tempdir()?;
    let root = parent.path().join("project");
    fs::create_dir_all(root.join(".idea/libraries"))?;
    fs::create_dir_all(root.join("deps/team libs"))?;
    fs::write(
        parent.path().join("outside.jar"),
        "not an allowed dependency",
    )?;
    fs::write(root.join("deps/team libs/ok.jar"), "")?;
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><modules><module filepath="$PROJECT_DIR$/lib.iml"/></modules></project>"#,
    )?;
    fs::write(
        root.join(".idea/libraries/other-name.xml"),
        r#"<component name="libraryTable">
      <library name="shared"><CLASSES><root url="jar://$PROJECT_DIR$/deps/team%20libs/ok.jar!/"/></CLASSES></library>
    </component>"#,
    )?;
    fs::write(
        root.join("lib.iml"),
        r#"<module><component>
      <orderEntry type="library" scope="PROVIDED" name="shared" level="project"/>
      <orderEntry type="library" name="absent" level="project"/>
      <orderEntry type="module-library" scope="TEST">
        <library name="blocked"><CLASSES>
          <root url="jar://$PROJECT_DIR$/../outside.jar!/"/>
          <root url="jar://$MAVEN_REPOSITORY$/%2e%2e/outside.jar!/"/>
          <root url="https://user:secret@example.invalid/never.jar"/>
        </CLASSES></library>
      </orderEntry>
    </component></module>"#,
    )?;
    let e = Engine::new(
        std::slice::from_ref(&root),
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let query = |args| e.call("analyze_dependencies", args, Default::default());
    let info = query(json!({"module":"lib","classpath":"testCompile"})).await?;
    assert_eq!(info["resolution"], "idea-libraries", "{info}");
    let libs = &info["libraries"];
    assert_eq!(libs["total"], 3, "{info}");
    assert_eq!(libs["incomplete"], true);
    let values = libs["items"].as_array().unwrap();
    let item = |key: &str| values.iter().find(|v| v["name"] == key).unwrap();
    assert_eq!(item("shared")["classes"], json!(["deps/team libs/ok.jar"]));
    for name in ["blocked", "absent"] {
        assert_eq!(item(name)["available"], false, "{info}");
        assert_eq!(item(name)["classes"], json!([]), "{info}");
    }
    assert!(!info.to_string().contains("secret") && !info.to_string().contains("outside.jar"));
    let single =
        query(json!({"module":"lib","classpath":"compile","library":"shared","limit":1})).await?;
    assert_eq!(single["libraries"]["total"], 1, "{single}");
    let runtime = query(json!({"module":"lib","classpath":"runtime"})).await?;
    assert_eq!(runtime["libraries"]["total"], 1, "{runtime}");
    Ok(())
}
