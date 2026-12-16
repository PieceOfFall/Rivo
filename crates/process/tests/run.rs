#![cfg(unix)]
use rivo_core::Budget;
use rivo_process::{run, terminal};
use std::time::Duration;

#[tokio::test]
async fn preserves_exit_code_and_truncates_floods_without_blocking() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let cmd = terminal("printf 'hello'; printf 'err' >&2; exit 7", true, tmp.path())?;
    let out = run(cmd, &Budget::seconds(3), 4096).await?;
    assert_eq!(out.code, Some(7));
    assert_eq!(out.stdout, b"hello");
    assert_eq!(out.stderr, b"err");
    let large = terminal("head -c 900000 /dev/zero", false, tmp.path())?;
    let out = run(large, &Budget::seconds(5), 512).await?;
    assert!(out.truncated);
    assert_eq!(out.stdout.len(), 512);
    Ok(())
}

#[tokio::test]
async fn timeout_terminates_the_whole_group_and_cancellation_propagates() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let cmd = terminal(
        "echo start; (sleep 0.4; touch late) & wait",
        true,
        tmp.path(),
    )?;
    let b = Budget::new(Default::default(), Duration::from_millis(120));
    let out = run(cmd, &b, 8192).await?;
    assert!(out.timed_out);
    assert!(out.text().contains("start"));
    let b = Budget::seconds(5);
    b.cancel.cancel();
    assert!(
        run(terminal("touch cancelled", false, tmp.path())?, &b, 64)
            .await
            .is_err()
    );
    tokio::time::sleep(Duration::from_millis(550)).await;
    assert!(!tmp.path().join("late").exists());
    assert!(!tmp.path().join("cancelled").exists());
    Ok(())
}
