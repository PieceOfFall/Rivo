//! A temporary binary-only Java 8 library is independent of the source
//! workspace. The call window must not change ordinary symbol visibility.
use super::{Arc, Config, Engine, OUT, Result, alternatives, calls, fs, json};
use rivo_toolchain::jdk::java_home;
use std::{path::Path, process::Command};

fn build_library(home: &Path, root: &Path, count: usize) -> Result<()> {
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
    compile_library(home, root, &code, "Batch000")
}

fn compile_library(home: &Path, root: &Path, code: &str, check: &str) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("Batch.java"), code)?;
    let mut compiler = Command::new(home.join("bin/javac"));
    if !home.join("jre/lib/rt.jar").is_file() {
        compiler.args(["--release", "8"]);
    }
    let run = compiler
        .current_dir(tmp.path())
        .args([
            "-proc:none",
            "-parameters",
            "-encoding",
            "UTF-8",
            "-d",
            ".",
            "Batch.java",
        ])
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let bytes = fs::read(tmp.path().join(format!("ledger/{check}.class")))?;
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

#[tokio::test]
async fn compiled_type_names_reserve_positions_without_loading_their_methods() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let mut library = String::from("package ledger;\n");
    for (label, count) in [("Ahead", 248), ("Tail", 2)] {
        for i in 0..count {
            library.push_str(&format!("interface checkqs{label}{i:03} {{}}\n"));
        }
    }
    compile_library(&home, dir.path(), &library, "checkqsAhead000")?;
    let mut source = String::from("package capacity;\nclass Handlers {\n");
    for i in 0..8 {
        source.push_str(&format!("    void checkqsCall{i}() {{}}\n"));
    }
    fs::write(dir.path().join("Handlers.java"), source + "}\n")?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let all = (0..8)
        .map(|i| format!("capacity.Handlers.checkqsCall{i}()"))
        .collect::<Vec<_>>();
    for _ in 0..2 {
        assert_eq!(alternatives(&engine, "checkqs").await?, all[..2]);
        assert_eq!(
            alternatives(&engine, "capacity.Handlers.checkqs").await?,
            all
        );
    }
    Ok(())
}

#[tokio::test]
async fn compiled_member_prefilter_keeps_pinyin_and_keyboard_alternatives() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let declarations = r#"package ledger;
class Toolset {
    public void 用户详情记录() {}
    public void 处理订单请求() {}
    public void 检查当前账户() {}
    public void registerInvoice() {}
    public void findAvailableRoutes() {}
    public void Σύστημα() {}
    public void Straße() {}
    public void नमस्ते() {}
}
"#;
    compile_library(&home, dir.path(), declarations, "Toolset")?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for (q, name) in [
        ("yhxqjl", "用户详情记录"),
        ("clddqq", "处理订单请求"),
        ("jcdqzh", "检查当前账户"),
        ("купшыеукШтмщшсу", "registerInvoice"),
        ("аштвФмфшдфидуКщгеуы", "findAvailableRoutes"),
        ("Toolset#Σύ", "Σύστημα"),
    ] {
        let tree = calls(&engine, q, OUT, json!({"depth":0})).await?;
        assert!(
            tree.contains(&format!("{name}()"))
                && tree.contains("lib/report.jar!/ledger/Toolset.class"),
            "{q} {tree}"
        );
    }
    for q in ["ledger.Toolset.yhxqjl", "ledger.Toolset.аштв"] {
        let message = calls(&engine, q, OUT, json!({"depth":0}))
            .await
            .unwrap_err()
            .to_string();
        assert!(message.contains("No callable symbol"), "{q} {message}");
    }
    Ok(())
}

#[tokio::test]
async fn compiled_member_classes_belong_to_their_binary_owner_scan() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    compile_library(
        &home,
        dir.path(),
        r#"package ledger;
class Cabinet {
    static class Drawer { }
    static class Shelf { Shelf(int level) {} }
    static Drawer drawer() { return new Drawer(); }
}
"#,
        "Cabinet",
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    for (name, signature) in [
        ("ledger.Cabinet.Drawer()", "Drawer()"),
        ("ledger.Cabinet.Drawer.Drawer()", "Drawer()"),
        ("ledger.Cabinet.Shelf(int)", "Shelf(int)"),
        ("ledger.Cabinet.Shelf.Shelf(int)", "Shelf(int)"),
    ] {
        let tree = calls(&engine, name, OUT, json!({"depth":0})).await?;
        assert_eq!(
            tree,
            format!(
                "└─ + {signature} [filePath=\"lib/report.jar!/ledger/Cabinet.class\", treePath=[]]"
            ),
            "{name}"
        );
    }
    for q in ["ledger.Cabinet.Shelf", "ledger.Cabinet$Shelf(int)"] {
        let err = calls(&engine, q, OUT, json!({"depth":0}))
            .await
            .unwrap_err();
        assert!(
            err.to_string().starts_with("No callable symbol found"),
            "{q} {err}"
        );
    }
    let text = calls(&engine, "ledger.Cabinet.Drawer", OUT, json!({"depth":0})).await?;
    assert!(
        text.contains("drawer()") && text.contains("Cabinet.class"),
        "{text}"
    );
    Ok(())
}

#[tokio::test]
async fn qualified_roots_filter_only_overrides_from_the_independent_short_pattern() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    compile_library(
        &home,
        dir.path(),
        r#"package ledger;
interface Contract { int statusBeacon(); int codeBeacon(); }
abstract class Transit implements Contract { public abstract int codeBeacon(); }
class Twin extends Transit {
    public int statusBeacon() { return 1; }
    public int codeBeacon() { return 2; }
    public int ownBeacon() { return 3; }
    public static int staticBeacon() { return 4; }
}
"#,
        "Twin",
    )?;
    fs::write(
        dir.path().join("Twin.java"),
        r#"package local;
public class Twin {
    public int statusBeacon() { return 5; }
    public int codeBeacon() { return 6; }
    public int ownBeacon() { return 7; }
    public static int staticBeacon() { return 8; }
}
"#,
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    for query in [
        "local.Twin.statusBeacon",
        "local.Twin.statusBeacon()",
        "local.Twin.codeBeacon",
    ] {
        let tree = calls(&engine, query, OUT, json!({"depth":1})).await?;
        assert!(tree.contains(r#"filePath="Twin.java""#), "{query} {tree}");
    }
    // For a bare class qualifier or a hash the foreign declaration
    // also matches a qualified search. The parent cannot hide that hit.
    for (query, method) in [
        ("Twin.statusBeacon", "statusBeacon"),
        ("local.Twin#statusBeacon", "statusBeacon"),
        ("local.Twin.ownBeacon", "ownBeacon"),
        ("local.Twin.staticBeacon", "staticBeacon"),
        ("ledger.Twin.statusBeacon", "statusBeacon"),
    ] {
        let mut names = alternatives(&engine, query).await?;
        names.sort();
        assert_eq!(
            names,
            [
                format!("ledger.Twin.{method}()"),
                format!("local.Twin.{method}()")
            ],
            "{query}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn navigation_collects_library_methods_even_when_the_project_declares_the_owner() -> Result<()>
{
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    compile_library(
        &home,
        dir.path(),
        r#"package ledger;
final class Totals {
    private int amount;
    public int amount() {return amount;}
    public long number(long n) {return n;}
    public int libraryOnly() {return 1;}
}"#,
        "Totals",
    )?;
    fs::write(
        dir.path().join("Totals.java"),
        r#"package ledger;
final class Totals {
    private int amount;
    private long number;
    public int amount() {return amount;}
    public long number(long n) {return n;}
    public int localOnly() {return 2;}
}"#,
    )?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for member in ["amount", "amount()", "number", "libraryOnly", "localOnly"] {
        let tree = calls(
            &e,
            &format!("ledger.Totals.{member}"),
            OUT,
            json!({"depth":0}),
        )
        .await?;
        let path = if member == "localOnly" {
            "Totals.java"
        } else {
            "lib/report.jar!/ledger/Totals.class"
        };
        assert!(tree.contains(path), "{member} {tree}");
    }
    Ok(())
}

#[tokio::test]
async fn equivalent_source_references_reach_a_binary_root_without_copying_its_body() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    compile_library(
        &home,
        dir.path(),
        r#"package ledger;
final class Meter {
    private int amount, read, hashCode, fee;
    public int fee(long n) {return read((int)n);}
    public int fee(int n) {return n;}
    public int amount() {return read(1);}
    public static int read(int n) {return n;}
    @Override public int hashCode() {return amount();}
}"#,
        "Meter",
    )?;
    fs::write(
        dir.path().join("Meter.java"),
        r#"package ledger;
final class Meter {
    private int amount, read, hashCode, fee;
    public int fee(long n) {return read((int)n);}
    public int fee(int n) {return n;}
    public int amount() {return read(1);}
    public int amount(int extra) {return extra;}
    public static int read(int n) {return n;}
    @Override public int hashCode() {return amount();}
}
class Shop {
    int total(Meter m) {return m.amount();}
    int other(Meter m) {return m.amount(2);}
    int quote(Meter m) {return m.fee(1L);}
    int discount(Meter m) {return m.fee(1);}
    int hash(Meter m) {return m.hashCode();}
    int live() {return Meter.read(3);}
}"#,
    )?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    // Only one declaration has overloads named amount. Its navigation
    // key includes the signature, while the other declaration's does not.
    let key = "ledger.Meter.amount()";
    assert_eq!(alternatives(&engine, key).await?, [key, key]);
    for (method, expected, excluded) in [
        (
            "fee(long)",
            "ledger.Shop.quote(Meter)",
            "ledger.Shop.discount(Meter)",
        ),
        (
            "read(int)",
            "ledger.Shop.live()",
            "ledger.Shop.total(Meter)",
        ),
        ("hashCode", "ledger.Shop.hash(Meter)", "ledger.Shop.live()"),
    ] {
        let name = format!("ledger.Meter.{method}");
        let incoming = calls(
            &engine,
            &name,
            super::IN,
            json!({"depth":1,"maxChildren":1000}),
        )
        .await?;
        assert!(
            incoming.contains("lib/report.jar!/ledger/Meter.class"),
            "{incoming}"
        );
        assert!(incoming.contains(expected), "{incoming}");
        assert!(!incoming.contains(excluded), "{incoming}");
        let outgoing = calls(&engine, &name, OUT, json!({"depth":1})).await?;
        assert!(
            outgoing.contains("lib/report.jar!/ledger/Meter.class"),
            "{outgoing}"
        );
        assert_eq!(outgoing.lines().count(), 1, "{outgoing}");
    }
    Ok(())
}

#[tokio::test]
async fn an_incoming_reference_uses_the_callers_binding_in_each_source_set() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let both = r#"
final class Both {
    private int amount, hashCode;
    public int amount() {return 1;}
    public int hashCode() {return 2;}
}"#;
    compile_library(
        &home,
        root,
        &format!("package ledger;{both}{}", both.replace("Both", "Jar")),
        "Both",
    )?;
    for path in [".idea", "src/ledger", "test/ledger"] {
        fs::create_dir_all(root.join(path))?;
    }
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><modules>
    <module filepath="$PROJECT_DIR$/sample.iml"/>
    </modules></project>"#,
    )?;
    fs::write(
        root.join("sample.iml"),
        r#"<module type="JAVA_MODULE" version="4">
  <component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17">
    <content url="file://$MODULE_DIR$">
      <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/>
      <sourceFolder url="file://$MODULE_DIR$/test" isTestSource="true"/>
    </content>
    <orderEntry type="inheritedJdk"/>
    <orderEntry type="sourceFolder" forTests="false"/>
    <orderEntry type="module-library" scope="TEST">
      <library name="report"><CLASSES><root url="jar://$MODULE_DIR$/lib/report.jar!/"/></CLASSES></library>
    </orderEntry>
  </component>
</module>"#,
    )?;
    fs::write(
        root.join("src/ledger/Both.java"),
        format!("package ledger;{both}"),
    )?;
    fs::write(
        root.join("src/ledger/Prod.java"),
        r#"package ledger;
class Prod {
    int balance(Both b) {return b.amount();}
    int digest(Object x) {return x.hashCode();}
    int specific(Both x) {return x.hashCode();}
    int invalid(Jar j) {return j.amount();}
}"#,
    )?;
    fs::write(
        root.join("test/ledger/Spec.java"),
        r#"package ledger;
class Spec {
    int balance(Both b) {return b.amount();}
    int amountFromTest(Jar b) {return b.amount();}
    int digest(Object x) {return x.hashCode();}
}"#,
    )?;
    let engine = Engine::new(&[root.to_owned()], Config::default())?;
    for owner in ["Both", "Jar"] {
        let amount = calls(
            &engine,
            &format!("ledger.{owner}.amount"),
            super::IN,
            json!({"depth":1}),
        )
        .await?;
        assert!(
            amount.contains(&format!("lib/report.jar!/ledger/{owner}.class")),
            "{amount}"
        );
        assert_eq!(
            amount.contains("ledger.Prod.balance(Both)"),
            owner == "Both",
            "{amount}"
        );
        assert_eq!(
            amount.contains("ledger.Spec.balance(Both)"),
            owner == "Both",
            "{amount}"
        );
        assert_eq!(
            amount.contains("ledger.Spec.amountFromTest(Jar)"),
            owner == "Jar",
            "{amount}"
        );
        assert!(!amount.contains("ledger.Prod.invalid"), "{amount}");
        let hash = calls(
            &engine,
            &format!("ledger.{owner}.hashCode"),
            super::IN,
            json!({"depth":1,"maxChildren":1000}),
        )
        .await?;
        assert!(hash.contains("ledger.Prod.digest(Object)"), "{owner}");
        assert!(hash.contains("ledger.Spec.digest(Object)"), "{owner}");
        assert_eq!(
            hash.contains("ledger.Prod.specific(Both)"),
            owner == "Both",
            "{owner}"
        );
    }
    Ok(())
}
