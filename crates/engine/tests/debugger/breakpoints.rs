//! Contract examples captured from IDEA with the same Java source.
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::{fs, path::Path, sync::Arc};

const FILE: &str = "src/demo/Trial.java";

fn engine(root: &Path) -> Result<Arc<Engine>> {
    Engine::new(
        &[root.to_owned()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )
}

#[tokio::test]
async fn set_update_filter_remove_and_persist_agent_breakpoints() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join("src/demo"))?;
    fs::write(
        dir.path().join(FILE),
        include_str!("../../../../tests/fixtures/jvm/Trial.java"),
    )?;
    let readonly = Engine::new(&[dir.path().into()], Config::default())?;
    assert!(!readonly.exposed("xdebug_set_breakpoints"));
    let e = engine(dir.path())?;
    let initial = e
        .call("xdebug_list_breakpoints", json!({}), Default::default())
        .await?;
    assert_eq!(initial["totalCount"], 2);
    assert_eq!(initial["enabledCount"], 0);
    assert_eq!(initial["breakpoints"][0]["id"], "default-java-exception");
    let set=e.call("xdebug_set_breakpoints",json!({"breakpoints":[{},
        {"line":4,"filePath":"D.java"},{"line":500,"filePath":FILE},
        {"line":4,"filePath":FILE,"condition":"n == 2","logExpression":"n","isLogMessage":true,"isLogStack":true,"suspendPolicy":"THREAD"},
        {"line":4,"filePath":FILE,"enabled":false},{"line":1,"filePath":FILE}]}),Default::default()).await?;
    assert_eq!(set["totalBreakpoints"], 3);
    let rows = &set["results"];
    assert_eq!(
        rows[0]["error"],
        "Provide filePath+line in location mode, or breakpointId in ID mode."
    );
    assert_eq!(rows[1]["error"], "File not found: D.java");
    assert_eq!(rows[2]["success"], false);
    assert_eq!(rows[3]["lineText"], "int value = n * 2;");
    let id = rows[3]["breakpointId"].as_str().unwrap();
    let canonical_root = rivo_core::canonical_path(dir.path())?;
    assert_eq!(
        rows[3]["added"],
        json!({"id":id,"type":"java-line","file":format!("file://{}/{}",canonical_root.display(),FILE),"line":4,"owner":"agent","enabled":true,"condition":"n == 2","logExpression":"n","isLogMessage":true,"isLogStack":true,"isCaptureThreadDump":false,"temporary":false,"suspendPolicy":"thread","hitCount":0})
    );
    assert_eq!(rows[4]["breakpointId"], id);
    assert_eq!(rows[4]["message"], "Updated existing breakpoint.");
    assert!(rows[4]["added"].get("condition").is_none());
    assert_eq!(rows[5]["success"], false);
    drop(e);
    let e = engine(dir.path())?;
    let list = e
        .call(
            "xdebug_list_breakpoints",
            json!({"filePath":FILE}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        list,
        json!({"breakpoints":[rows[4]["added"]],"totalCount":1,"enabledCount":0})
    );
    let update = e
        .call(
            "xdebug_set_breakpoints",
            json!({"breakpoints":[{"breakpointId":id,"enabled":true}]}),
            Default::default(),
        )
        .await?;
    assert_eq!(update["results"][0]["added"]["enabled"], true);
    let removed=e.call("xdebug_remove_breakpoints",json!({"breakpoints":[{"owner":"user","line":4,"filePath":FILE},{"owner":"agent","breakpointId":id},{"owner":"agent","breakpointId":id}]}),Default::default()).await?;
    assert_eq!(removed["results"][0]["removed"], false);
    assert_eq!(removed["results"][1]["removedCount"], 1);
    assert_eq!(removed["results"][2]["removedCount"], 0);
    assert_eq!(removed["totalBreakpoints"], 2);
    Ok(())
}

#[tokio::test]
async fn method_and_exception_metadata_are_separate_and_user_owned_entries_are_preserved()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join(".idea"))?;
    fs::write(
        dir.path().join(".idea/workspace.xml"),
        r#"<project><component name="XDebuggerManager"><breakpoint-manager><breakpoints><line-breakpoint enabled="true" type="java-line"><url>file://$PROJECT_DIR$/src/demo/Trial.java</url><line>3</line></line-breakpoint></breakpoints></breakpoint-manager></component></project>"#,
    )?;
    fs::create_dir_all(dir.path().join("src/demo"))?;
    fs::write(
        dir.path().join(FILE),
        include_str!("../../../../tests/fixtures/jvm/Trial.java"),
    )?;
    let e = engine(dir.path())?;
    let method=e.call("jvm_debug_set_method_breakpoint",json!({"classPattern":"demo.Trial","methodName":"twice","enabled":false,"watchEntry":true,"watchExit":true}),Default::default()).await?;
    assert_eq!(method["created"], true);
    let all = e
        .call("xdebug_list_breakpoints", json!({}), Default::default())
        .await?;
    let generic = all["breakpoints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|bp| bp["id"] == method["breakpointId"])
        .unwrap();
    assert_eq!(generic["type"], "java-wildcard-method");
    assert_eq!(
        method["breakpoint"],
        json!({"id":method["breakpointId"],"owner":"agent","classPattern":"demo.Trial","methodName":"twice","watchEntry":true,"watchExit":true,"emulated":true,"enabled":false,"isLogMessage":false,"isLogStack":false,"suspendPolicy":"all"})
    );
    let ex = e
        .call(
            "jvm_debug_set_exception_breakpoint",
            json!({"exceptionClass":"java.lang.IllegalStateException","enabled":false}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        ex["breakpoint"],
        json!({"id":ex["breakpointId"],"owner":"agent","exceptionClass":"java.lang.IllegalStateException","isDefault":false,"notifyCaught":true,"notifyUncaught":true,"enabled":false,"isLogMessage":false,"isLogStack":false,"suspendPolicy":"all"})
    );
    let list = e
        .call(
            "jvm_debug_list_exception_breakpoints",
            json!({}),
            Default::default(),
        )
        .await?;
    assert_eq!(list["totalCount"], 2);
    assert_eq!(list["breakpoints"][0]["owner"], "user");
    let methods = e
        .call(
            "jvm_debug_list_method_breakpoints",
            json!({}),
            Default::default(),
        )
        .await?;
    assert_eq!(methods["breakpoints"], json!([method["breakpoint"]]));
    let removed = e
        .call(
            "xdebug_remove_breakpoints",
            json!({"breakpoints":[{"owner":"agent"}]}),
            Default::default(),
        )
        .await?;
    assert_eq!(removed["results"][0]["removedCount"], 2);
    let list = e
        .call(
            "xdebug_list_breakpoints",
            json!({"filePath":FILE}),
            Default::default(),
        )
        .await?;
    assert_eq!(list["breakpoints"][0]["line"], 4);
    assert_eq!(list["breakpoints"][0]["owner"], "user");
    Ok(())
}
