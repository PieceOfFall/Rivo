//! A temporary binary-only Java 8 library is independent of the source
//! workspace. The call window must not change ordinary symbol visibility.
use super::{Arc, Config, Engine, OUT, Result, alternatives, calls, fs, json};
use rivo_toolchain::jdk::java_home;
use std::{path::Path, process::Command};

fn build_library(home: &Path, root: &Path, count: usize) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut code = String::from("package ledger;\n");
    for i in 0..count {
        let access = ["public", "private", "protected", ""][i % 4];
        code.push_str(&format!(
            "class Batch{i:03} {{ {access} void syncBatchTotals(int item) {{}} }}\n"
        ));
    }
    code.push_str(
        r#"
class Audit {
    public void auditVisible() {}
    private void auditHidden(long transaction) {}
    private static void checkReceipt() {}
}
interface Policy { void closeAccountingPeriod(long n); }
abstract class Region implements Policy {}
abstract class Branch extends Region {}
class Store extends Branch { public void closeAccountingPeriod(long n) {} }
class Merchant { public void closeAccountingPeriod(long n) {} }
interface Balance { void adjustLedgerValue(int n); }
class Cash implements Balance { public void adjustLedgerValue(int n) {} }
class Sale extends Cash { @Override public void adjustLedgerValue(int n) {} }
class Payment { public void adjustLedgerValue(int n) {} }
"#,
    );
    fs::write(tmp.path().join("Batch.java"), code)?;
    let mut compiler = Command::new(home.join("bin/javac"));
    if !home.join("jre/lib/rt.jar").is_file() {
        compiler.args(["--release", "8"]);
    }
    let run = compiler
        .current_dir(tmp.path())
        .args(["-proc:none", "-parameters", "-d", ".", "Batch.java"])
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let bytes = fs::read(tmp.path().join("ledger/Batch000.class"))?;
    assert_eq!(&bytes[6..8], &[0, 52]);
    fs::create_dir(root.join("lib"))?;
    let jar = Command::new(home.join("bin/jar"))
        .current_dir(tmp.path())
        .arg("cf")
        .arg(root.join("lib/report.jar"))
        .arg("ledger")
        .output()?;
    assert!(
        jar.status.success(),
        "{}",
        String::from_utf8_lossy(&jar.stderr)
    );
    Ok(())
}

#[tokio::test]
async fn wide_compiled_overload_search_includes_the_end_of_the_archive() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    const COUNT: usize = 140;
    build_library(&home, dir.path(), COUNT)?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let expected = (0..COUNT)
        .map(|i| format!("ledger.Batch{i:03}.syncBatchTotals(int)"))
        .collect::<Vec<_>>();
    for q in [
        "syncBatchTotals",
        "syncBatchTotals(int)",
        "ledger.syncBatchTot",
        "ledger.syBT",
    ] {
        let choices = alternatives(&engine, q).await?;
        assert_eq!(choices.len(), COUNT, "{q}");
        assert_eq!(choices, expected, "{q}");
    }
    for number in [0, 1, 97, 137, 139] {
        let tree = calls(&engine, &expected[number], OUT, json!({"depth":0})).await?;
        assert!(
            tree.contains(&format!("lib/report.jar!/ledger/Batch{number:03}.class")),
            "{tree}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn navigation_can_show_private_declarations_without_publishing_them_to_other_modes()
-> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    build_library(&home, dir.path(), 4)?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for q in [
        "ledger.Audit.auditHidden(long)",
        "ledger.Audit.checkReceipt()",
    ] {
        let tree = calls(&engine, q, OUT, json!({"depth":0})).await?;
        assert!(
            tree.contains("lib/report.jar!/ledger/Audit.class"),
            "{tree}"
        );
    }
    let e = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    assert!(
        calls(
            &e,
            "ledger.Audit.auditHidden(long)",
            OUT,
            json!({"depth":0})
        )
        .await
        .is_err()
    );
    assert!(
        calls(&e, "ledger.Audit.auditVisible()", OUT, json!({"depth":0}))
            .await?
            .contains("auditVisible()")
    );
    assert_eq!(
        alternatives(&engine, "ledger.Audit.audit").await?,
        [
            "ledger.Audit.auditHidden(long)",
            "ledger.Audit.auditVisible()"
        ]
    );
    Ok(())
}

fn source() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Account.java"),
        r#"package books;
interface Account { void applyInvoiceCredit(int amount); }
class DefaultAccount implements Account { public void applyInvoiceCredit(int amount) {} }
class SpecialAccount extends DefaultAccount {
    @Override public void applyInvoiceCredit(int amount) {}
}
class Other { public void applyInvoiceCredit(int amount) {} }
"#,
    )?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    Ok((dir, e))
}

#[tokio::test]
async fn only_bare_name_searches_collapse_verified_overrides() -> Result<()> {
    let (_root, e) = source()?;
    for q in ["applyInvoiceCredit", "applyInvoiceCre", "applyIC"] {
        let names = alternatives(&e, q).await?;
        let ours = names
            .iter()
            .filter(|s| s.starts_with("books."))
            .map(String::as_str)
            .collect::<Vec<_>>();
        assert_eq!(
            ours,
            [
                "books.Account.applyInvoiceCredit(int)",
                "books.Other.applyInvoiceCredit(int)"
            ],
            "{q}"
        );
        assert_eq!(
            alternatives(&e, &format!("books.{q}")).await?.len(),
            4,
            "{q}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn unqualified_fuzzy_matches_also_collapse_compiled_interface_implementations() -> Result<()>
{
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    build_library(&home, dir.path(), 4)?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for q in ["adjustLedgerValue", "adjustLedgerVal"] {
        assert_eq!(
            alternatives(&e, q).await?,
            [
                "ledger.Balance.adjustLedgerValue(int)",
                "ledger.Payment.adjustLedgerValue(int)"
            ]
        );
        assert_eq!(alternatives(&e, &format!("ledger.{q}")).await?.len(), 4);
    }
    Ok(())
}

#[tokio::test]
async fn indirect_binary_inheritance_is_checked_even_when_intermediate_classes_have_no_hits()
-> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    build_library(&home, dir.path(), 4)?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for name in ["closeAccountingPeriod", "closeAccountingPe", "closeAP"] {
        let names = alternatives(&e, name).await?;
        let local = names
            .iter()
            .filter(|s| s.starts_with("ledger."))
            .map(String::as_str)
            .collect::<Vec<_>>();
        assert_eq!(
            local,
            [
                "ledger.Merchant.closeAccountingPeriod(long)",
                "ledger.Policy.closeAccountingPeriod(long)"
            ],
            "{name}"
        );
        let all = alternatives(&e, &format!("ledger.{name}")).await?;
        assert_eq!(all.len(), 3, "{name}: {all:?}");
    }
    Ok(())
}

#[tokio::test]
async fn warm_archive_candidates_are_verified_against_the_current_sources_and_jar() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let replacement = tempfile::tempdir()?;
    build_library(&home, dir.path(), 3)?;
    build_library(&home, replacement.path(), 7)?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let member = "ledger.syBT";
    let original = alternatives(&engine, member).await?;
    assert_eq!(original.len(), 3);
    assert_eq!(alternatives(&engine, member).await?, original);
    fs::write(
        dir.path().join("Extra.java"),
        "package ledger; class Extra { void syncBatchTotals(int value) {} }",
    )?;
    let updated = alternatives(&engine, member).await?;
    assert_eq!(updated.len(), 4, "{updated:?}");
    assert!(
        updated
            .iter()
            .any(|s| s == "ledger.Extra.syncBatchTotals(int)")
    );
    fs::rename(
        replacement.path().join("lib/report.jar"),
        dir.path().join("lib/report.jar"),
    )?;
    let changed = alternatives(&engine, member).await?;
    assert_eq!(changed.len(), 8, "{changed:?}");
    assert!(
        changed
            .iter()
            .any(|s| s == "ledger.Batch006.syncBatchTotals(int)")
    );
    // Reusing the name search must not reuse a resolved symbol or its parameters.
    let id = "ledger.Batch006.syncBatchTotals(int)";
    let tree = calls(&engine, id, OUT, json!({"depth":0})).await?;
    assert!(
        tree.contains("lib/report.jar!/ledger/Batch006.class"),
        "{tree}"
    );
    Ok(())
}
