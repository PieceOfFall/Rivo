#![cfg(unix)]
use anyhow::Result;
use rivo_core::Project;
use rivo_process::{Supervisor, terminal};
use std::{fs, time::Duration};

#[tokio::test]
async fn timeout_is_observational_and_stop_is_explicit() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = Project::open(tmp.path())?;
    let supervisor = Supervisor::default();
    let long = supervisor.start(
        &p,
        "task",
        terminal("printf 'first'; sleep 30", true, p.root())?,
    )?;
    let short = supervisor.start(
        &p,
        "task",
        terminal("printf 'out'; printf 'err' >&2", true, p.root())?,
    )?;
    assert_ne!(long.id, short.id);
    assert_eq!(
        long.wait(Duration::from_millis(60), &Default::default())
            .await?,
        None
    );
    assert_eq!(
        short
            .wait(Duration::from_secs(3), &Default::default())
            .await?,
        Some(0)
    );
    assert!(fs::read_to_string(&short.path)?.contains("err"));
    assert!(short.preview(2).await?.ends_with("<truncated>"));
    assert!(supervisor.owns_output(&long.path));
    long.stop();
    assert_eq!(
        long.wait(Duration::from_secs(3), &Default::default())
            .await?,
        Some(-1)
    );
    Ok(())
}
