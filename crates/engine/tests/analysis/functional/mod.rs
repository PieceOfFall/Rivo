mod lambda;
mod references;
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

fn fixture(src: &str, enhanced: bool) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Scope.java"), src)?;
    let e = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced,
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    Ok((dir, e))
}

async fn change(e: &Arc<Engine>, symbol: &str, new: &str, snippet: &str) -> Result<Value> {
    e.call(
        "rename_refactoring",
        json!({"pathInProject":"Scope.java","symbolName":symbol,
        "newName":new,"contextSnippet":snippet,"applyAutomaticRenamers":false}),
        Default::default(),
    )
    .await
}

async fn usage_lines(e: &Arc<Engine>, target: &str) -> Result<Vec<u64>> {
    let result = e
        .call(
            "find_usages",
            json!({"symbolFqn":target}),
            Default::default(),
        )
        .await?;
    Ok(result["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["startLine"].as_u64().unwrap())
        .collect())
}
