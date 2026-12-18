//! The executable, project model, debugger and MCP binding all participate.
use anyhow::{Context, Result};
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

mod depth;
mod pages;

const TRIAL: &str = "src/demo/Trial.java";
const HEAP: &str = "src/demo/HeapTrial.java";

struct Project {
    root: tempfile::TempDir,
    engine: Arc<Engine>,
}
impl Project {
    fn new() -> Result<Self> {
        Self::with_mode(false)
    }
    fn with_mode(enhanced: bool) -> Result<Self> {
        let root = tempfile::tempdir()?;
        fs::create_dir_all(root.path().join("src/demo"))?;
        fs::create_dir_all(root.path().join(".run"))?;
        fs::write(
            root.path().join(TRIAL),
            include_str!("../../../../tests/fixtures/jvm/Trial.java"),
        )?;
        fs::write(
            root.path().join(HEAP),
            include_str!("../../../../tests/fixtures/jvm/HeapTrial.java"),
        )?;
        fs::write(
            root.path().join(".run/Trial.run.xml"),
            r#"<component name="ProjectRunConfigurationManager"><configuration name="Trial" type="Application"><option name="MAIN_CLASS_NAME" value="demo.Trial"/><module name="demo"/></configuration></component>"#,
        )?;
        let engine = Engine::new(
            &[root.path().into()],
            Config {
                profile: Profile::Development,
                enhanced,
                ..Default::default()
            },
        )?;
        Ok(Self { root, engine })
    }
    async fn call(&self, name: &str, args: Value) -> Result<Value> {
        self.engine
            .call(name, args, Default::default())
            .await
            .with_context(|| name.to_owned())
    }
    fn uri(&self, path: &str) -> String {
        let root = rivo_core::canonical_path(self.root.path())
            .unwrap_or_else(|_| self.root.path().to_path_buf());
        format!("file://{}/{path}", root.display())
    }
}

#[tokio::test]
async fn reference_breakpoint_variable_step_and_terminal_output() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = Project::new()?;
    assert_eq!(
        p.call("xdebug_get_debugger_status", json!({})).await?,
        json!({"sessions":[]})
    );
    let bp = p
        .call(
            "xdebug_set_breakpoints",
            json!({"breakpoints":[{"filePath":TRIAL,"line":4}]}),
        )
        .await?;
    assert_eq!(bp["results"][0]["success"], true);
    let session = p
        .call(
            "xdebug_start_debugger_session",
            json!({"configurationName":"Trial","graceWaitMs":5000}),
        )
        .await?;
    let id = session["sessionId"].as_str().unwrap();
    assert_eq!(session["state"], "paused", "{session}");
    assert_eq!(session["output"], "");
    assert_eq!(session["runConfigurationName"], "Trial");
    assert!(std::path::Path::new(session["fullOutputPath"].as_str().unwrap()).is_file());
    let status = p.call("xdebug_get_debugger_status", json!({})).await?;
    assert_eq!(
        status,
        json!({"activeSessionId":id,"sessions":[{"sessionId":id,"name":"Trial","runConfigurationName":"Trial","state":"paused","currentPosition":{"filePath":p.uri(TRIAL),"line":4}}]})
    );
    let threads = p.call("xdebug_get_threads", json!({})).await?;
    let current = &threads["threads"][0];
    assert_eq!(current["isCurrent"], true);
    assert_eq!(current["frameCount"], 2);
    let stack = p
        .call("xdebug_get_stack", json!({"threadId":current["id"]}))
        .await?;
    assert_eq!(
        stack,
        json!({"frames":[{"presentation":"twice:4, Trial (demo)","index":0,"file":p.uri(TRIAL),"line":4,"isCurrent":true},{"presentation":"main:9, Trial (demo)","index":1,"file":p.uri(TRIAL),"line":9,"isCurrent":false}],"threadId":current["id"],"totalFrames":2})
    );
    assert_eq!(
        p.call("xdebug_get_frame_values", json!({})).await?,
        "└─ n = 0\n"
    );
    assert_eq!(
        p.call("xdebug_get_value_by_path", json!({"path":["n"]}))
            .await?,
        "n = 0"
    );
    assert_eq!(
        p.call("xdebug_evaluate_expression", json!({"expression":"n + 7"}))
            .await?,
        "n + 7 = 7"
    );
    let edit = p
        .call("xdebug_set_variable", json!({"path":["n"],"newValue":"6"}))
        .await?;
    assert_eq!(
        edit,
        json!({"path":["n"],"oldValue":"0","newValue":"6","applied":true})
    );
    let step = p
        .call(
            "xdebug_control_session",
            json!({"action":"STEP_OVER","timeout":5000}),
        )
        .await?;
    assert_eq!(
        step,
        json!({"status":"paused","sessionId":id,"newPosition":{"filePath":p.uri(TRIAL),"line":5},"frameValues":"├─ n = 6\n└─ value = 12\n","breakpointErrorsTail":[]})
    );
    assert_eq!(
        p.call("xdebug_get_process_output", json!({})).await?,
        json!({"sessionId":id,"output":"","startLine":0,"endLine":0,"availableStartLine":0,"availableEndLine":0,"isRunning":true})
    );
    let dump = p
        .call(
            "jvm_debug_get_thread_dump",
            json!({"count":2,"interval":50,"includeExtended":false}),
        )
        .await?;
    assert_eq!(dump["dumps"].as_array().unwrap().len(), 2);
    let first = &dump["dumps"][0];
    assert!(first["platformThreadCount"].as_u64().unwrap() > 0);
    let text = p
        .call("read_file", json!({"file_path":first["fullOutputPath"]}))
        .await?;
    assert!(
        text.as_str()
            .unwrap()
            .contains("demo.Trial.twice(Trial.java:5)")
    );
    assert_eq!(
        p.call("xdebug_get_frame_values", json!({})).await?,
        "├─ n = 6\n└─ value = 12\n"
    );
    let muted = p
        .call("xdebug_set_breakpoints_muted", json!({"muted":true}))
        .await?;
    assert_eq!(muted, json!({"sessionId":id,"breakpointsMuted":true}));
    let stop = p
        .call(
            "xdebug_control_session",
            json!({"action":"RESUME","timeout":5000}),
        )
        .await?;
    assert_eq!(
        stop,
        json!({"status":"stopped","sessionId":id,"breakpointsMuted":true,"breakpointErrorsTail":[]})
    );
    let status = p.call("xdebug_get_debugger_status", json!({})).await?;
    assert_eq!(
        status,
        json!({"sessions":[{"sessionId":id,"name":"Trial","state":"stopped","exitCode":0}]})
    );
    let output = p
        .call(
            "xdebug_get_process_output",
            json!({"sessionId":id,"maxLines":2}),
        )
        .await?;
    assert_eq!(output["output"].as_str().unwrap().trim(), "12\n2");
    assert_eq!(output["availableEndLine"], 4);
    assert_eq!(output["endLine"], 2);
    assert!(
        p.call("xdebug_get_process_output", json!({}))
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn file_launch_temporary_breakpoint_run_to_line_and_stop() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = Project::new()?;
    p.call(
        "xdebug_set_breakpoints",
        json!({"breakpoints":[{"line":4,"filePath":TRIAL,"temporary":true}]}),
    )
    .await?;
    let start = p
        .call(
            "xdebug_start_debugger_session",
            json!({"filePath":TRIAL,"line":7,"graceWaitMs":0}),
        )
        .await?;
    let id = &start["sessionId"];
    let pause = p
        .call(
            "xdebug_control_session",
            json!({"action":"WAIT_FOR_PAUSE","timeout":5000}),
        )
        .await?;
    assert_eq!(pause["newPosition"]["line"], 4);
    let status = p
        .call("xdebug_list_breakpoints", json!({"filePath":TRIAL}))
        .await?;
    assert_eq!(status["totalCount"], 0);
    let moved = p
        .call(
            "xdebug_run_to_line",
            json!({"filePath":TRIAL,"line":11,"timeout":5000}),
        )
        .await?;
    assert_eq!(
        moved,
        json!({"sessionId":id,"outcome":"paused","currentPosition":{"filePath":p.uri(TRIAL),"line":11}})
    );
    let result = p
        .call("xdebug_control_session", json!({"action":"STOP"}))
        .await?;
    assert_eq!(result["status"], "stopped");
    Ok(())
}

#[tokio::test]
async fn conditional_tracepoints_drain_once_and_bad_expressions_are_reported() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = Project::new()?;
    p.call("xdebug_set_breakpoints",json!({"breakpoints":[
        {"filePath":TRIAL,"line":4,"condition":"n > 0","isLogMessage":true,"suspendPolicy":"NONE","logExpression":"n + 2"},
        {"filePath":TRIAL,"line":5,"condition":"n == 2","temporary":true},
        {"filePath":TRIAL,"line":11,"condition":"foo + bar","temporary":true}
    ]})).await?;
    let first=p.call("xdebug_start_debugger_session",json!({"configurationName":"Trial","programArguments":"one \"two three\"","graceWaitMs":6000})).await?;
    assert_eq!(first["state"], "paused", "{first}");
    let dump = p
        .call(
            "xdebug_control_session",
            json!({"action":"DRAIN_EVENTS","clearEventsAfterRead":false}),
        )
        .await?;
    assert_eq!(dump["newPosition"]["line"], 5);
    assert_eq!(dump["frameValues"], "├─ n = 2\n└─ value = 4\n");
    let events = dump["tracepointOutputsTail"].as_array().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["type"], "TRACEPOINT_OUTPUT");
    assert_eq!(
        events[0]["message"],
        "Breakpoint reached at demo.Trial.twice(Trial.java:4)\n3\n"
    );
    assert_eq!(
        events[1]["message"],
        "Breakpoint reached at demo.Trial.twice(Trial.java:4)\n4\n"
    );
    let array = p
        .call(
            "xdebug_evaluate_expression",
            json!({"frameIndex":1,"expression":"args[1]"}),
        )
        .await?;
    assert_eq!(array, "args[1] = \"two three\"");
    let expr = p
        .call(
            "xdebug_evaluate_expression",
            json!({"expression":"n == 2 && (value / n) == 2 ? n * 3 : 0"}),
        )
        .await?;
    assert_eq!(expr, "n == 2 && (value / n) == 2 ? n * 3 : 0 = 6");
    assert!(
        p.call(
            "xdebug_evaluate_expression",
            json!({"expression":"n++; return 2"})
        )
        .await
        .is_err()
    );
    let resume = p
        .call(
            "xdebug_control_session",
            json!({"action":"RESUME","timeout":5000}),
        )
        .await?;
    assert_eq!(resume["newPosition"]["line"], 11, "{resume}");
    assert_eq!(
        resume["breakpointErrorsTail"][0]["type"],
        "BREAKPOINT_ERROR"
    );
    let e = p
        .call("xdebug_control_session", json!({"action":"DRAIN_EVENTS"}))
        .await?;
    assert_eq!(e["tracepointOutputsTail"].as_array().unwrap().len(), 1);
    assert_eq!(e["breakpointErrorsTail"], json!([]));
    let stopped = p
        .call(
            "xdebug_control_session",
            json!({"action":"RESUME","timeout":0}),
        )
        .await?;
    assert_eq!(stopped["status"], "running");
    Ok(())
}

#[tokio::test]
async fn method_trace_field_edits_invocation_and_a_held_reference() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = Project::new()?;
    p.call("jvm_debug_set_method_breakpoint",json!({"classPattern":"demo.HeapTrial","methodName":"total","watchEntry":true,"isLogMessage":true})).await?;
    p.call(
        "xdebug_set_breakpoints",
        json!({"breakpoints":[{"line":18,"filePath":HEAP}]}),
    )
    .await?;
    let start = p
        .call(
            "xdebug_start_debugger_session",
            json!({"filePath":HEAP,"line":14,"graceWaitMs":6000}),
        )
        .await?;
    assert_eq!(start["state"], "paused", "{start}");
    let label = p
        .call(
            "xdebug_get_value_by_path",
            json!({"path":["child","label"]}),
        )
        .await?;
    assert_eq!(label, "label = \"child\"");
    for (path, value) in [
        (json!(["child", "label"]), "\"新值\""),
        (json!(["child", "data", "1"]), "22"),
        (json!(["child", "count"]), "20"),
    ] {
        let edited = p
            .call("xdebug_set_variable", json!({"path":path,"newValue":value}))
            .await?;
        assert_eq!(edited["applied"], true);
    }
    let expr = p
        .call(
            "xdebug_evaluate_expression",
            json!({"expression":"child.total()"}),
        )
        .await?;
    assert_eq!(expr, "child.total() = 42");
    let call = p
        .call(
            "xdebug_control_session",
            json!({"action":"RESUME","timeout":5000}),
        )
        .await?;
    assert_eq!(call["newPosition"]["line"], 12, "{call}");
    let step = p
        .call(
            "xdebug_control_session",
            json!({"action":"STEP_OUT","timeout":5000}),
        )
        .await?;
    assert_eq!(step["newPosition"]["line"], 18, "{step}");
    p.call("xdebug_set_breakpoints_muted", json!({"muted":true}))
        .await?;
    p.call(
        "xdebug_control_session",
        json!({"action":"RESUME","timeout":5000}),
    )
    .await?;
    let output = p
        .call(
            "xdebug_get_process_output",
            json!({"sessionId":start["sessionId"]}),
        )
        .await?;
    assert_eq!(output["output"], "新值:42\n");
    Ok(())
}

#[tokio::test]
async fn wait_can_be_cancelled_and_another_client_can_pause_and_stop() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = Project::new()?;
    let file = "src/demo/Waiting.java";
    fs::write(
        p.root.path().join(file),
        "package demo;\npublic class Waiting {\n public static void main(String[] args) throws Exception {\n  Thread.sleep(30000);\n }\n}\n",
    )?;
    let start = p
        .call(
            "xdebug_start_debugger_session",
            json!({"filePath":file,"line":3,"graceWaitMs":500}),
        )
        .await?;
    assert_eq!(start["state"], "running");
    let cancel = rivo_core::CancellationToken::new();
    let pending = p.engine.call(
        "xdebug_control_session",
        json!({"action":"WAIT_FOR_PAUSE","timeout":5000}),
        cancel.clone(),
    );
    let cancel_after = async {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        cancel.cancel();
    };
    let (result, _) = tokio::join!(pending, cancel_after);
    assert!(result.unwrap_err().to_string().contains("cancelled"));
    let wait = p.call(
        "xdebug_control_session",
        json!({"action":"WAIT_FOR_PAUSE","timeout":5000}),
    );
    let pause = async {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        p.call("xdebug_control_session", json!({"action":"PAUSE"}))
            .await
    };
    let (wait, pause) = tokio::join!(wait, pause);
    assert_eq!(wait?["status"], "paused");
    assert_eq!(pause?["status"], "paused");
    let stop = p
        .call("xdebug_control_session", json!({"action":"STOP"}))
        .await?;
    assert_eq!(stop["status"], "stopped");
    Ok(())
}

#[tokio::test]
async fn caught_exception_stops_on_throw_and_preserves_original_handler() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = Project::new()?;
    let file = "src/demo/Failure.java";
    fs::write(
        p.root.path().join(file),
        r#"package demo;
public class Failure {
    public static void main(String[] args) {
        try {
            throw new IllegalStateException("caught");
        } catch (IllegalStateException ex) {
            System.out.println(ex.getMessage());
        }
    }
}
"#,
    )?;
    p.call("jvm_debug_set_exception_breakpoint",json!({"exceptionClass":"java.lang.IllegalStateException","notifyCaught":true,"notifyUncaught":false})).await?;
    let start = p
        .call(
            "xdebug_start_debugger_session",
            json!({"filePath":file,"line":3,"graceWaitMs":6000}),
        )
        .await?;
    assert_eq!(start["state"], "paused", "{start}");
    let stack = p.call("xdebug_get_stack", json!({})).await?;
    assert_eq!(stack["frames"][0]["line"], 5, "{stack}");
    let resumed = p
        .call("xdebug_control_session", json!({"action":"RESUME"}))
        .await?;
    assert_eq!(resumed["status"], "stopped");
    let output = p
        .call(
            "xdebug_get_process_output",
            json!({"sessionId":start["sessionId"]}),
        )
        .await?;
    assert_eq!(output["output"], "caught\n");
    Ok(())
}

#[tokio::test]
async fn heap_baseline_delta_instances_grouped_fields_and_static_retention() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = Project::new()?;
    p.call(
        "xdebug_set_breakpoints",
        json!({"breakpoints":[{"line":15,"filePath":HEAP,"temporary":true}]}),
    )
    .await?;
    let start = p
        .call(
            "xdebug_start_debugger_session",
            json!({"filePath":HEAP,"line":14,"graceWaitMs":6000}),
        )
        .await?;
    assert_eq!(start["state"], "paused", "{start}");
    let before = p
        .call("jvm_debug_memory_class_snapshot", json!({"gcCycles":1}))
        .await?;
    assert_eq!(
        before,
        json!({"snapshotId":before["snapshotId"],"truncated":false,"classes":[]})
    );
    let move_to = p
        .call(
            "xdebug_run_to_line",
            json!({"filePath":HEAP,"line":18,"timeout":5000}),
        )
        .await?;
    assert_eq!(move_to["currentPosition"]["line"], 18);
    let diff=p.call("jvm_debug_memory_class_snapshot",json!({"baselineId":before["snapshotId"],"includePackagePrefixes":["demo."],"gcBefore":false})).await?;
    let classes = diff["classes"].as_array().unwrap();
    assert_eq!(classes.len(), 1, "{diff}");
    let ty = &classes[0]["typeHandle"];
    assert_eq!(
        classes[0],
        json!({"typeHandle":ty,"name":"demo.HeapTrial","count":2,"baselineCount":0,"delta":2})
    );
    assert!(
        p.call(
            "jvm_debug_memory_get_instances",
            json!({"typeHandle":"not-issued"})
        )
        .await
        .is_err()
    );
    let objects = p
        .call(
            "jvm_debug_memory_get_instances",
            json!({"typeHandle":ty,"limit":2}),
        )
        .await?;
    assert_eq!(objects["typeName"], "demo.HeapTrial");
    assert_eq!(objects["totalCount"], 2);
    let fields = objects["fieldHints"].as_array().unwrap();
    assert!(
        fields
            .iter()
            .any(|f| f["name"] == "root" && f["isStatic"] == true)
    );
    let first = &objects["instances"][0]["handle"];
    let second = &objects["instances"][1]["handle"];
    let reads = p
        .call(
            "jvm_debug_memory_read_fields",
            json!({"reads":[
        {"handle":first,"fieldPath":"count"},{"handle":second,"fieldPath":"count"},
        {"typeHandle":ty,"fieldPath":"root","label":"head"},
        {"typeHandle":ty,"fieldPath":"root.next","label":"tail"},
        {"handle":first,"fieldPath":"invalid"},
        {"handle":"@9999999","fieldPath":"label"}
    ],"groupBy":["count"]}),
        )
        .await?;
    assert_eq!(reads["entries"][0]["value"], "0");
    assert_eq!(reads["groups"][0]["key"], "count=0");
    assert_eq!(reads["groups"][0]["count"], 2);
    assert!(reads["entries"][4]["error"].is_string());
    assert!(reads["entries"][5]["error"].is_string());
    let root = &reads["entries"][2]["objectHandle"];
    let leaf = &reads["entries"][3]["objectHandle"];
    assert_ne!(root, leaf);
    let paths = p
        .call(
            "jvm_debug_memory_closest_gc_roots",
            json!({"objectHandles":[leaf]}),
        )
        .await?;
    assert_eq!(paths["backend"], "memory_agent");
    assert!(paths["typeHints"].is_array(), "{paths}");
    let nodes = paths["trees"][0]["nodes"].as_array().unwrap();
    assert_eq!(nodes[0]["node"]["handle"], *leaf);
    assert!(
        nodes
            .iter()
            .any(|row| row["node"]["typeName"] == "Root" && row["parentId"] == 1),
        "{paths}"
    );
    let parent = nodes
        .iter()
        .find(|row| row["node"]["handle"] == *root && row["parentId"] == 1)
        .with_context(|| format!("Missing parent in {paths}"))?;
    assert!(
        nodes.iter().any(|row| row["parentId"] == parent["id"]
            && row["edge"]["terminalReason"] == "static-field"),
        "{paths}"
    );
    assert!(paths.to_string().contains("root"), "{paths}");
    assert!(paths.to_string().contains("next"), "{paths}");
    p.call("xdebug_control_session", json!({"action":"STOP"}))
        .await?;
    Ok(())
}

#[tokio::test]
async fn resume_arms_a_new_breakpoint_before_executing_the_next_line() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = Project::new()?;
    p.call(
        "xdebug_set_breakpoints",
        json!({"breakpoints":[{"filePath":TRIAL,"line":4,"temporary":true}]}),
    )
    .await?;
    let session = p
        .call(
            "xdebug_start_debugger_session",
            json!({"configurationName":"Trial","graceWaitMs":10000}),
        )
        .await?;
    assert_eq!(session["state"], "paused", "{session}");
    // Round-trip through the worker while paused, then change the store and
    // resume in back-to-back requests, without waiting for a polling interval.
    let stack = p.call("xdebug_get_stack", json!({})).await?;
    assert_eq!(stack["frames"][0]["line"], 4);
    let response = p.call("xdebug_set_breakpoints",
        json!({"breakpoints":[{"filePath":TRIAL,"line":5,"condition":"n == 0","temporary":true}]})).await?;
    assert_eq!(response["results"][0]["success"], true, "{response}");
    let resume = json!({"action":"RESUME","timeout":10000});
    let paused = p.call("xdebug_control_session", resume.clone()).await?;
    assert_eq!(paused["newPosition"]["line"], 5, "{paused}");
    assert_eq!(paused["breakpointErrorsTail"], json!([]));
    assert!(paused["frameValues"].as_str().unwrap().contains("n = 0"));
    let stopped = p.call("xdebug_control_session", resume).await?;
    assert_eq!(stopped["status"], "stopped", "{stopped}");
    assert_eq!(stopped["breakpointErrorsTail"], json!([]));
    let output = p
        .call(
            "xdebug_get_process_output",
            json!({"sessionId":session["sessionId"]}),
        )
        .await?;
    assert_eq!(output["exitCode"], 0, "{output}");
    assert_eq!(output["output"], "0\n2\n4\n6\n");
    Ok(())
}
