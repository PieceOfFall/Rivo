//! Match IDEA's optional automatic renamers and the checked Java API.
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

const APP: &str = "src/app/App.java";
const API: &str = "src/app/Api.java";
const RUN: &str = ".run/Local.run.xml";

fn fixture(enhanced: bool) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join("src/app"))?;
    fs::create_dir_all(dir.path().join(".run"))?;
    fs::write(
        dir.path().join(API),
        "package app;\npublic interface Api { String format(String s); }\n",
    )?;
    fs::write(
        dir.path().join(APP),
        r#"package app;
public class App implements Api {
    @Override public String format(String s) { return s.trim(); }
    public String format(int n) { return format(String.valueOf(n)); }
    public static void main(String[] args) {
        App instance = new App();
        System.out.println(instance.format("A ") + instance.format(42));
    }
}
"#,
    )?;
    fs::write(
        dir.path().join("src/app/Client.java"),
        r#"package app;
class Client { String call(Api a){return a.format("one")+a.format("two");} }
"#,
    )?;
    fs::write(
        dir.path().join(RUN),
        r#"<component name="ProjectRunConfigurationManager">
<configuration name="Start" type="Application">
  <option name="MAIN_CLASS_NAME" value="app.App" />
  <option name="PROGRAM_PARAMETERS" value="app.App"/>
  <envs><env name="KEY" value="keep-this-private"/></envs>
</configuration>
</component>"#,
    )?;
    let engine = Engine::new(
        &[dir.path().to_owned()],
        Config {
            profile: Profile::Development,
            enhanced,
            ..Default::default()
        },
    )?;
    Ok((dir, engine))
}

async fn rename(e: &Arc<Engine>, params: Value) -> Result<Value> {
    e.call("rename_refactoring", params, Default::default())
        .await
}

#[tokio::test]
async fn strict_rename_updates_only_verified_jvm_entrypoints_and_preserves_private_settings()
-> Result<()> {
    for enhanced in [false, true] {
        let (root, e) = fixture(enhanced)?;
        let original = fs::read_to_string(root.path().join(RUN))?;
        let mut args =
            json!({"pathInProject":APP,"symbolName":"App","newName":"Runner","preview":true});
        let result = rename(&e, args.clone()).await?;
        assert_eq!(result["affects"], json!({"files":2,"usages":3}), "{result}");
        if enhanced {
            let mut preview_args = args.clone();
            preview_args.as_object_mut().unwrap().remove("preview");
            let diff = e
                .call("preview_refactoring", preview_args, Default::default())
                .await?;
            let text = diff["diff"].as_str().unwrap();
            assert!(text.contains(RUN));
            assert!(!text.contains("keep-this-private"));
            assert!(!text.contains("PROGRAM_PARAMETERS"));
        }
        assert_eq!(fs::read_to_string(root.path().join(RUN))?, original);
        args["preview"] = false.into();
        let applied = rename(&e, args).await?;
        assert_eq!(applied["applied"], true, "{applied}");
        assert_eq!(applied["affects"], result["affects"]);
        assert_eq!(
            fs::read_to_string(root.path().join(RUN))?,
            original.replacen("app.App", "app.Runner", 1)
        );
        let run = e
            .call(
                "execute_run_configuration",
                json!({"configurationName":"Start"}),
                Default::default(),
            )
            .await?;
        assert_eq!(run["output"], "A42\n", "{run}");
    }
    Ok(())
}

#[tokio::test]
async fn interface_and_implementation_rename_obey_automatic_overload_selection() -> Result<()> {
    for (enhanced, auto, reported) in [
        (false, None, 7),
        (false, Some(false), 6),
        (false, Some(true), 7),
        (true, None, 4),
    ] {
        let (root, e) = fixture(enhanced)?;
        let mut args = json!({"pathInProject":APP,"symbolName":"format","newName":"display","targetIndex":1,"preview":true});
        if let Some(auto) = auto {
            args["applyAutomaticRenamers"] = json!(auto);
        }
        let preview = rename(&e, args.clone()).await?;
        assert_eq!(preview["ok"], true, "{preview}");
        assert_eq!(
            preview["affects"],
            json!({"files":3,"usages":reported}),
            "{preview}"
        );
        assert_eq!(
            preview["resolvedSymbol"]["declarationFile"],
            if enhanced { APP } else { API }
        );
        assert!(fs::read_to_string(root.path().join(APP))?.contains("format(String s)"));
        args["preview"] = false.into();
        let result = rename(&e, args).await?;
        assert_eq!(result["applied"], true, "{result}");
        assert_eq!(result["affects"], preview["affects"]);
        let text = fs::read_to_string(root.path().join(APP))?;
        assert!(
            text.contains("display(String s)")
                && text.contains("return display(String.valueOf(n))"),
            "{text}"
        );
        let changed = !enhanced && auto != Some(false);
        assert_eq!(text.contains("display(int n)"), changed, "{text}");
        assert_eq!(text.contains("instance.display(42)"), changed, "{text}");
        let run = e
            .call(
                "execute_run_configuration",
                json!({"configurationName":"Start"}),
                Default::default(),
            )
            .await?;
        assert_eq!(run["output"], "A42\n", "{run}");
    }
    Ok(())
}

#[tokio::test]
async fn selection_errors_are_actionable_and_leave_the_source_unmodified() -> Result<()> {
    let (root, e) = fixture(false)?;
    let before = fs::read_to_string(root.path().join(APP))? + "// formatformatformat\n";
    fs::write(root.path().join(APP), &before)?;
    let common = json!({"pathInProject":APP,"symbolName":"format","newName":"changed"});
    let cases = [
        (json!({"targetIndex":0}), "target_index_out_of_range"),
        (json!({"targetIndex":-1}), "target_index_out_of_range"),
        (
            json!({"targetIndex":4294967297_i64}),
            "target_index_out_of_range",
        ),
        (
            json!({"contextSnippet":"formatformat"}),
            "snippet_not_unique",
        ),
        (json!({"targetIndex":3}), "target_index_out_of_range"),
        (json!({"contextSnippet":"other"}), "name_mismatch"),
        (json!({"contextSnippet":"format(zz)"}), "snippet_not_found"),
        (json!({"contextSnippet":"format("}), "snippet_not_unique"),
        (json!({"line":0,"column":1}), "position_out_of_bounds"),
        (json!({"line":300,"column":1}), "position_out_of_bounds"),
        (json!({"line":5,"column":24}), "name_mismatch"),
    ];
    for (extra, kind) in cases {
        let mut args = common.clone();
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let response = rename(&e, args).await?;
        assert_eq!(response["error"]["kind"], kind, "{extra} -> {response}");
        assert_eq!(response["applied"], false);
    }
    assert_eq!(fs::read_to_string(root.path().join(APP))?, before);
    Ok(())
}

#[tokio::test]
async fn junit_selectors_are_scoped_to_the_declaring_class() -> Result<()> {
    let (root, e) = fixture(false)?;
    let case = "src/app/Checks.java";
    fs::write(
        root.path().join(case),
        "package app;\n@interface Test {}\nclass Checks { @Test void verify(){} }\nclass Other { @Test void verify(){} }\n",
    )?;
    let config = root.path().join(".run/Tests.run.xml");
    let xml = r#"<component name="ProjectRunConfigurationManager">
<configuration name="First" type="JUnit"><option name="MAIN_CLASS_NAME" value="app.Checks"/><option name="METHOD_NAME" value="verify"/></configuration>
<configuration name="Second" type="JUnit"><option name="MAIN_CLASS_NAME" value="app.Other"/><option name="METHOD_NAME" value="verify"/></configuration>
</component>"#;
    fs::write(&config, xml)?;
    let result = rename(
        &e,
        json!({"pathInProject":case,"symbolName":"verify","newName":"check","targetIndex":1}),
    )
    .await?;
    assert_eq!(result["applied"], true, "{result}");
    assert_eq!(
        fs::read_to_string(&config)?,
        xml.replacen("verify", "check", 1)
    );
    Ok(())
}
