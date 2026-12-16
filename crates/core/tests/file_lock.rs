use rivo_core::ExclusiveLock;
use std::fs::{File, TryLockError};

#[test]
fn release_is_independent_of_inherited_descriptors() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("writer.lock");
    let file = File::create(&path)?;
    // A fork in an unrelated thread duplicates the open file description.
    // try_clone models the same ownership without a scheduling race.
    let inherited = file.try_clone()?;
    let writer = ExclusiveLock::try_acquire(file)?;
    assert!(matches!(
        ExclusiveLock::try_open(&path),
        Err(TryLockError::WouldBlock)
    ));
    drop(writer);
    let next = ExclusiveLock::try_open(&path)?;
    drop(inherited);
    assert!(matches!(
        ExclusiveLock::try_open(&path),
        Err(TryLockError::WouldBlock)
    ));
    drop(next);
    drop(ExclusiveLock::try_open(&path)?);
    Ok(())
}

#[test]
fn drop_on_error_preserves_existing_file_and_distinguishes_io_from_contention() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("writer.lock");
    std::fs::write(&path, b"stable")?;
    let failed = || -> anyhow::Result<()> {
        let _lock = ExclusiveLock::open_or_busy(&path, "busy")?;
        let error = ExclusiveLock::open_or_busy(&path, "busy").err().unwrap();
        assert_eq!(error.to_string(), "busy");
        anyhow::bail!("operation failed")
    };
    assert_eq!(failed().unwrap_err().to_string(), "operation failed");
    let _next = ExclusiveLock::open_or_busy(&path, "busy")?;
    assert_eq!(std::fs::read(&path)?, b"stable");
    let error = ExclusiveLock::open_or_busy(dir.path(), "busy")
        .err()
        .unwrap();
    assert!(error.downcast_ref::<std::io::Error>().is_some());
    Ok(())
}
