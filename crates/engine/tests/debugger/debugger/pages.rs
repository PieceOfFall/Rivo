use super::{Project, Result, TRIAL, Value, json};

async fn paused(enhanced: bool) -> Result<Project> {
    let project = Project::with_mode(enhanced)?;
    project
        .call(
            "xdebug_set_breakpoints",
            json!({"breakpoints":[{"filePath":TRIAL,"line":4,"temporary":true}]}),
        )
        .await?;
    let start = project
        .call(
            "xdebug_start_debugger_session",
            json!({"filePath": TRIAL, "line": 7, "graceWaitMs": 15000}),
        )
        .await?;
    assert_eq!(start["state"], "paused", "{start}");
    Ok(project)
}

async fn failure(project: &Project, tool: &str, args: Value) -> String {
    project
        .engine
        .call(tool, args, Default::default())
        .await
        .unwrap_err()
        .to_string()
}

#[tokio::test]
async fn strict_pages_keep_the_pinned_thread_and_require_the_returned_label() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = paused(false).await?;
    let all = p.call("xdebug_get_threads", json!({"limit":501})).await?;
    assert_eq!(all["limit"], 200);
    let rows = all["threads"].as_array().unwrap();
    assert_eq!(all["totalCount"], rows.len());
    assert_eq!(rows[0]["isCurrent"], true);
    assert_eq!(rows[1], rows[0]);
    assert_eq!(
        p.call("xdebug_get_threads", json!({"offset":1,"limit":1}))
            .await?["threads"],
        json!([rows[0]])
    );
    let label = rows[0]["id"].as_str().unwrap();
    let page = p
        .call("xdebug_get_stack", json!({"threadId":label,"limit":501}))
        .await?;
    assert_eq!(page["frames"].as_array().unwrap().len(), 2);
    for thread in ["1", "missing", &label.replace("main", "other")] {
        let error = failure(&p, "xdebug_get_stack", json!({"threadId":thread})).await;
        assert!(
            error.starts_with(&format!(
                "Thread '{thread}' not found. Available threads: [{label}"
            )),
            "{error}"
        );
        assert_eq!(error.matches(label).count(), 1);
    }
    for tool in ["xdebug_get_stack", "xdebug_get_threads"] {
        assert_eq!(
            failure(&p, tool, json!({"offset":-1})).await,
            "Offset cannot be negative."
        );
        for limit in [0, -1] {
            assert_eq!(
                failure(&p, tool, json!({"limit":limit})).await,
                "Limit must be positive."
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn enhanced_thread_pages_are_unique_and_accept_the_raw_jvm_id() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = paused(true).await?;
    let all = p.call("xdebug_get_threads", json!({"limit":500})).await?;
    assert_eq!(all["limit"], 500);
    let rows = all["threads"].as_array().unwrap();
    assert_eq!(rows.iter().filter(|r| r["isCurrent"] == true).count(), 1);
    let label = rows[0]["id"].as_str().unwrap();
    let id = label
        .split_once('@')
        .unwrap()
        .1
        .split([' ', ':'])
        .next()
        .unwrap();
    let page = p
        .call(
            "xdebug_get_stack",
            json!({"threadId":id,"offset":1,"limit":1}),
        )
        .await?;
    assert_eq!(page["frames"][0]["index"], 1);
    assert_eq!(page["threadId"], label);
    assert!(
        p.call(
            "xdebug_get_stack",
            json!({"threadId":format!("other@{id}")})
        )
        .await
        .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn process_output_validates_the_available_window_and_allows_the_end_cursor() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = paused(false).await?;
    let tool = "xdebug_get_process_output";
    assert_eq!(
        failure(&p, tool, json!({"startLine":-1})).await,
        "startLine cannot be negative."
    );
    assert_eq!(
        failure(&p, tool, json!({"startLine":2})).await,
        "startLine 2 is outside the available line range 0..0."
    );
    for max in [-2, 0, 10001, i32::MAX] {
        assert_eq!(
            failure(&p, tool, json!({"maxLines":max})).await,
            "maxLines must be between 1 and 10000."
        );
    }
    let session = p
        .call(
            "xdebug_control_session",
            json!({"action":"RESUME","timeout":10000}),
        )
        .await?;
    assert_eq!(session["status"], "stopped");
    let id = &session["sessionId"];
    assert_eq!(
        failure(&p, tool, json!({"sessionId":id,"startLine":5})).await,
        "startLine 5 is outside the available line range 0..4."
    );
    let page = p.call(tool, json!({"sessionId":id,"startLine":4})).await?;
    assert_eq!(page["output"], "");
    assert_eq!(page["endLine"], 4);
    Ok(())
}

#[tokio::test]
async fn heap_rejects_malformed_and_unissued_handles_without_losing_other_entries() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = paused(false).await?;
    let error = failure(
        &p,
        "jvm_debug_memory_get_instances",
        json!({"typeHandle":"missing"}),
    )
    .await;
    assert_eq!(error, "Type handle 'missing' not found.");
    let reads = p.call("jvm_debug_memory_read_fields", json!({"reads":[
        {"handle":"missing","fieldPath":"count"}, {"handle":"@999999999","fieldPath":"count"}
    ]})).await?;
    assert_eq!(
        reads["entries"][0]["error"],
        "handle must be an object handle such as `@123`."
    );
    assert_eq!(
        reads["entries"][1]["error"],
        "Object handle '@999999999' not found."
    );
    let error = failure(
        &p,
        "jvm_debug_memory_closest_gc_roots",
        json!({"objectHandles":["missing"]}),
    )
    .await;
    assert_eq!(error, "Object handle 'missing' not found.");
    assert_eq!(
        p.call("xdebug_get_stack", json!({})).await?["totalFrames"],
        2
    );
    Ok(())
}

#[tokio::test]
async fn invalid_control_session_identifies_an_unallocated_id() -> Result<()> {
    let p = Project::new()?;
    let error = failure(
        &p,
        "xdebug_control_session",
        json!({"sessionId":"missing","action":"PAUSE","timeout":1000}),
    )
    .await;
    assert_eq!(
        error,
        "SESSION_NOT_FOUND: Session 'missing' was never allocated."
    );
    Ok(())
}
