use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;

#[tokio::test]
async fn plain_connection_cannot_claim_an_air_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    let err = engine
        .call(
            "air_set_session_title",
            json!({"title":"Inspect changes"}),
            Default::default(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "This tool requires a private Air session connection"
    );
    Ok(())
}

#[tokio::test]
async fn chrome_connection_preparation_only_returns_location_hints() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let engine = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let result = engine
        .call("prepare_chrome_auto_connect", json!({}), Default::default())
        .await?;
    assert!(
        result["candidates"]
            .as_array()
            .is_some_and(|dirs| !dirs.is_empty()
                && dirs.iter().all(|v| v
                    .as_str()
                    .is_some_and(|s| std::path::Path::new(s).is_absolute()))),
        "{result}"
    );
    assert!(std::fs::read_dir(dir.path())?.next().is_none());
    Ok(())
}

#[tokio::test]
async fn titles_are_delivered_only_to_the_private_connection() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    let (session, mut title) = rivo_engine::Session::private_air();
    let (_, other) = rivo_engine::Session::private_air();
    let input = "查".repeat(280);
    engine
        .call_in_session(
            "air_set_session_title",
            json!({"title":input}),
            Default::default(),
            session.clone(),
        )
        .await?;
    assert!(title.has_changed()?);
    assert_eq!(title.borrow_and_update().chars().count(), 256);
    assert!(other.borrow().is_empty());
    drop(title);
    assert!(
        engine
            .call_in_session(
                "air_set_session_title",
                json!({"title":"after disconnect"}),
                Default::default(),
                session
            )
            .await
            .is_err()
    );
    assert!(std::fs::read_dir(dir.path())?.next().is_none());
    Ok(())
}
