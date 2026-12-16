use super::{Project, Result, fs, json};

async fn stop_at(path: &str, source: &str, entry: u32, target: u32) -> Result<Project> {
    let p = Project::new()?;
    fs::write(p.root.path().join(path), source)?;
    p.call(
        "xdebug_set_breakpoints",
        json!({"breakpoints":[{"filePath":path,"line":target,"temporary":true}]}),
    )
    .await?;
    let session = p
        .call(
            "xdebug_start_debugger_session",
            json!({"filePath":path,"line":entry,"graceWaitMs":15000}),
        )
        .await?;
    assert_eq!(session["state"], "paused", "{session}");
    Ok(p)
}

#[tokio::test]
async fn recursion_indices_are_stable_across_stack_pages() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = stop_at(
        "src/demo/Deep.java",
        include_str!("../../../../../tests/fixtures/jvm/Deep.java"),
        11,
        8,
    )
    .await?;
    let tool = "xdebug_get_stack";
    let whole = p.call(tool, json!({"limit":1000})).await?;
    assert_eq!(whole["totalFrames"], 522);
    let frames = whole["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 522);
    assert_eq!(frames[0]["presentation"], "descend:8, Deep (demo) [521]");
    assert_eq!(frames[520]["presentation"], "descend:6, Deep (demo) [1]");
    assert_eq!(frames[521]["presentation"], "main:12, Deep (demo)");
    let default = p.call(tool, json!({})).await?;
    assert_eq!(default["frames"], json!(&frames[..200]));
    for offset in [0usize, 1, 199, 200, 201, 520, 521, 522, 523] {
        let page = p.call(tool, json!({"offset":offset, "limit":2})).await?;
        assert_eq!(
            page["frames"],
            json!(&frames[offset.min(522)..(offset + 2).min(522)])
        );
    }
    assert_eq!(
        p.call(tool, json!({"limit":501})).await?["frames"][500],
        frames[500]
    );
    Ok(())
}

#[tokio::test]
async fn mutual_recursion_only_numbers_the_current_method() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let p = stop_at(
        "src/demo/Mutual.java",
        include_str!("../../../../../tests/fixtures/jvm/Mutual.java"),
        15,
        6,
    )
    .await?;
    let tool = "xdebug_get_stack";
    let stack = p.call(tool, json!({"limit":2000})).await?;
    let frames = stack["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 1202);
    assert_eq!(frames[0]["presentation"], "left:6, Mutual (demo) [601]");
    assert_eq!(frames[1]["presentation"], "right:12, Mutual (demo)");
    assert_eq!(frames[2]["presentation"], "left:8, Mutual (demo) [600]");
    let page = p.call(tool, json!({"offset":1197, "limit":20})).await?;
    assert_eq!(page["frames"], json!(&frames[1197..]));
    assert_eq!(
        page["frames"][3]["presentation"],
        "left:8, Mutual (demo) [1]"
    );
    Ok(())
}
