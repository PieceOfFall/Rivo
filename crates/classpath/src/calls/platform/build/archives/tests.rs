use super::{BATCH, Budget, Kind, Root, visit};
use anyhow::{Result, bail};
use rivo_core::{CancellationToken, Project};
use std::{fs::File, io::Write, time::Duration};
use zip::{ZipWriter, write::SimpleFileOptions};

fn archive() -> Result<(tempfile::TempDir, Root)> {
    let temp = tempfile::tempdir()?;
    let owner = Project::open(temp.path())?;
    let path = temp.path().join("lib.jar");
    let mut out = ZipWriter::new(File::create(&path)?);
    for index in 0..BATCH * 5 + 1 {
        out.start_file(
            format!("sample/C{index}.class"),
            SimpleFileOptions::default(),
        )?;
        out.write_all(&index.to_be_bytes())?;
    }
    out.finish()?;
    let stamp = owner.stamp(&path, 4 << 20)?;
    Ok((
        temp,
        Root {
            owner,
            path,
            kind: Kind::SdkJar,
            stamp,
        },
    ))
}

#[test]
fn cancellation_and_bad_class_disconnect_the_reader_before_join() -> Result<()> {
    let (_dir, root) = archive()?;
    let roots = &[root];
    let token = CancellationToken::new();
    let budget = Budget::new(token.clone(), Duration::from_secs(10));
    let mut total = 0;
    let interrupted = visit(roots, &budget, |_, _, _, _| {
        total += 1;
        if total == BATCH + 1 {
            token.cancel();
        }
        Ok(())
    });
    assert!(interrupted.unwrap_err().to_string().contains("cancelled"));
    assert_eq!(total, BATCH + 1);
    let invalid = visit(roots, &Budget::seconds(10), |_, _, _, bytes| {
        crate::classfile::members(bytes)?;
        Ok(())
    });
    assert!(
        invalid
            .unwrap_err()
            .to_string()
            .contains("Invalid classfile header")
    );
    let mut seen = 0_usize;
    visit(roots, &Budget::seconds(10), |root, module, name, bytes| {
        assert_eq!((root, module), (0, None));
        assert_eq!(name, format!("sample/C{seen}"));
        assert_eq!(bytes, seen.to_be_bytes());
        seen += 1;
        Ok(())
    })?;
    assert_eq!(seen, BATCH * 5 + 1);
    Ok(())
}

#[test]
fn archive_errors_reach_the_caller_even_when_no_batch_arrives() -> Result<()> {
    let (_dir, root) = archive()?;
    std::fs::write(&root.path, b"incomplete archive")?;
    let result = visit(&[root], &Budget::seconds(10), |_, _, _, _| {
        bail!("unexpected entry")
    });
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("Cannot open archive")
    );
    Ok(())
}
