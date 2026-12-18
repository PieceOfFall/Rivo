use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::{fs, sync::Arc};

fn fixture() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join(".run"))?;
    fs::create_dir(dir.path().join("inner"))?;
    fs::write(
        dir.path().join("Start.java"),
        r#"class Start {
    public static void main(String[] a) throws Exception {
        System.out.println("Hello " + String.join(" ",a) + " env=" + System.getenv("LOCAL"));
        System.out.println(System.getProperty("user.dir"));
        if(a.length>0 && a[0].equals("wait")) Thread.sleep(800);
        System.out.println("bye");
    }
}
"#,
    )?;
    fs::write(
        dir.path().join(".run/Hello.run.xml"),
        r#"<component name="ProjectRunConfigurationManager">
     <configuration default="false" name="Hello" type="Application" factoryName="Application">
       <option name="MAIN_CLASS_NAME" value="Start"/>
       <option name="PROGRAM_PARAMETERS" value="World"/>
       <option name="WORKING_DIRECTORY" value="$PROJECT_DIR$"/>
       <envs><env name="LOCAL" value="original"/><env name="API_TOKEN" value="TOP_SECRET"/></envs>
     </configuration>
    </component>"#,
    )?;
    let e = Engine::new(
        &[dir.path().into()],
        Config {
            enhanced: true,
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    Ok((dir, e))
}
#[tokio::test]
async fn named_run_configuration_overrides_only_one_launch_and_reports_real_process_output()
-> Result<()> {
    let (dir, e) = fixture()?;
    let list = e
        .call("get_run_configurations", json!({}), Default::default())
        .await?;
    assert_eq!(list["configurations"][0]["name"], "Hello");
    assert_eq!(
        list["configurations"][0]["supportsDynamicLaunchOverrides"],
        true
    );
    assert!(!list.to_string().contains("TOP_SECRET"));
    let result=e.call("execute_run_configuration",json!({"configurationName":"Hello","programArguments":"\"my friend\"","envs":{"LOCAL":"temporary"},"workingDirectory":"inner"}),Default::default()).await?;
    assert_eq!(result["exitCode"], 0, "{result}");
    let output = result["output"].as_str().unwrap();
    assert!(output.contains("Hello my friend env=temporary"));
    assert!(output.contains(dir.path().join("inner").to_str().unwrap()));
    assert_eq!(
        fs::read_to_string(result["fullOutputPath"].as_str().unwrap())?,
        output
    );
    let numbered = e
        .call(
            "read_file",
            json!({"file_path":result["fullOutputPath"]}),
            Default::default(),
        )
        .await?;
    assert!(numbered.as_str().unwrap().contains("L1: Hello my friend"));
    let again = e
        .call(
            "execute_run_configuration",
            json!({"configurationName":"Hello"}),
            Default::default(),
        )
        .await?;
    assert!(
        again["output"]
            .as_str()
            .unwrap()
            .contains("Hello World env=original")
    );
    Ok(())
}

#[tokio::test]
async fn run_points_keep_background_process_alive_after_wait_timeout() -> Result<()> {
    let (_dir, e) = fixture()?;
    let points = e
        .call(
            "get_run_configurations",
            json!({"filePath":"Start.java"}),
            Default::default(),
        )
        .await?;
    assert_eq!(points["runPoints"][0]["line"], 2);
    let result = e
        .call(
            "execute_run_configuration",
            json!({"filePath":"Start.java","line":2,"programArguments":"wait","timeout":50}),
            Default::default(),
        )
        .await?;
    assert!(result.get("exitCode").is_none());
    let path = result["fullOutputPath"].as_str().unwrap();
    let deadline = rivo_core::Budget::seconds(5);
    while !fs::read_to_string(path)?.contains("bye") {
        deadline.check()?;
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(
        e.call(
            "execute_run_configuration",
            json!({"filePath":"Start.java","line":2,"configurationName":"Hello"}),
            Default::default()
        )
        .await
        .is_err()
    );
    assert!(
        e.call(
            "execute_run_configuration",
            json!({"configurationName":"Hello","workingDirectory":".."}),
            Default::default()
        )
        .await
        .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn strict_java8_launch_points_work_from_class_and_method_and_obey_module_level() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("src/demo"))?;
    fs::create_dir(root.join(".run"))?;
    fs::create_dir(root.join(".idea"))?;
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><modules><module filepath="$PROJECT_DIR$/demo.iml"/></modules></project>"#,
    )?;
    fs::write(
        root.join("demo.iml"),
        r#"<module><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_1_8"/></module>"#,
    )?;
    fs::write(
        root.join(".run/App.run.xml"),
        r#"<component name="ProjectRunConfigurationManager"><configuration default="false" name="App" type="Application" factoryName="Application"><option name="MAIN_CLASS_NAME" value="demo.App"/><module name="demo"/></configuration></component>"#,
    )?;
    let path = "src/demo/App.java";
    fs::write(
        root.join(path),
        r#"package demo;

public class App {
    public static void main(String[] values) {
        System.out.println("started on " + values[0]);
    }
}
class Invalid {
    void main() {}
}
class Other {
    public void main(String[] args) {}
}
"#,
    )?;
    fs::write(root.join("notes.txt"), "no point")?;
    let e = Engine::new(
        &[root.to_owned()],
        Config {
            profile: Profile::Development,
            ..Config::default()
        },
    )?;
    let canonical_root = rivo_core::canonical_path(root)?;
    let list = |args| e.call("get_run_configurations", args, Default::default());
    assert_eq!(
        list(json!({})).await?,
        json!({"configurations":[{
            "name":"App","description":"Java application configuration",
            "supportsDynamicLaunchOverrides":true,"workingDirectory":canonical_root
        }]})
    );
    let actions = "Run 'App'\nDebug 'App'\nRun 'App' with Coverage\nRun with Profiler";
    for source in [
        path.to_owned(),
        root.join(path).to_string_lossy().to_string(),
    ] {
        let points = list(json!({"filePath":source})).await?;
        assert_eq!(
            points,
            json!({"filePath":source,"runPoints":[
                {"line":3,"description":actions,"elementText":"demo.App"},
                {"line":4,"description":actions,"elementText":"main(String[] values): void of class demo.App"}
            ]})
        );
    }
    assert_eq!(
        list(json!({"filePath":"notes.txt"})).await?,
        json!({"filePath":"notes.txt","runPoints":[]})
    );
    assert_eq!(
        list(json!({"filePath":"absent.java"}))
            .await
            .unwrap_err()
            .to_string(),
        "File not found: absent.java"
    );
    if rivo_toolchain::jdk::java_home().is_some() {
        for line in [3, 4] {
            let out = e
                .call(
                    "execute_run_configuration",
                    json!({"filePath":path,"line":line,"programArguments":line.to_string()}),
                    Default::default(),
                )
                .await?;
            assert_eq!(out["exitCode"], 0, "{out}");
            assert_eq!(
                out["output"].as_str().unwrap().trim(),
                format!("started on {line}")
            );
        }
    }
    for line in [8, 9, 11, 12] {
        assert!(
            e.call(
                "execute_run_configuration",
                json!({"filePath":path,"line":line}),
                Default::default()
            )
            .await
            .is_err()
        );
    }
    Ok(())
}
