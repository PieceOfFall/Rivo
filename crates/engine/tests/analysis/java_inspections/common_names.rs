//! Nullability belongs to an overload, even in a large workspace where a
//! short method name occurs on hundreds of unrelated receiver types.
use super::{findings, workspace};
use anyhow::{Result, ensure};
use std::fs;

const CALLER: &str = r#"package tester;
class Caller {
    int risky(Service service) { return service.load(/* current */).length(); }
    int plain(Plain plain) { return plain.load().length(); }
    int resolved(Service service) { return service.load(1).length(); }
    void store(Service service) { service.put(null); }
    void unmarked(Plain plain) { plain.put(null); }
}"#;
const SERVICE: &str = r#"package tester;
import org.jetbrains.annotations.NotNull;
import org.jetbrains.annotations.Nullable;
class Service {
    @Nullable String load() { return null; }
    String load(int n) { return "ok"; }
    void put(@NotNull String key) {}
}
class Plain {
    String load() { return "ok"; }
    void put(String key) {}
}"#;

#[tokio::test]
async fn java8_common_method_names_keep_flow_contracts_across_annotation_edits() -> Result<()> {
    let many: String = (0..310)
        .map(|n| {
            format!("class Other{n} {{String load(){{return \"ok\";}} void put(String k){{}}}}\n")
        })
        .collect();
    let (root, engine) = workspace(&[
        ("Caller.java", CALLER),
        ("Service.java", SERVICE),
        ("Many.java", &format!("package tester;\n{many}")),
    ])?;
    let path = root.path().join("src/tester/Service.java");
    let plain = SERVICE.replace("@Nullable ", "").replace("@NotNull ", "");
    for (source, expected) in [
        (SERVICE, &[3, 6][..]),
        (&plain, &[][..]),
        (SERVICE, &[3, 6][..]),
    ] {
        fs::write(&path, source)?;
        let rows = findings(&engine, "Caller", "warning").await?;
        ensure!(!rows.iter().any(|r| r["severity"] == "ERROR"), "{rows:?}");
        let mut lines = rows
            .iter()
            .filter(|row| row["inspectionId"] == "DataFlowIssue")
            .map(|row| row["line"].as_u64().unwrap())
            .collect::<Vec<_>>();
        lines.sort_unstable();
        assert_eq!(lines, expected, "{rows:?}");
    }
    Ok(())
}

#[tokio::test]
async fn java8_wide_calls_keep_nullable_results_and_late_non_null_parameters() -> Result<()> {
    let parameters: String = (0..70).map(|i| format!("int p{i}, ")).collect();
    let numbers = "0, ".repeat(70);
    let unconstrained = "_, ".repeat(70);
    let service = format!(
        r#"package tester;
class Wide {{
    @org.jetbrains.annotations.Contract("{unconstrained}_ -> param71")
    String last({parameters}String key) {{ return key; }}
    @org.jetbrains.annotations.Nullable String get({parameters}@org.jetbrains.annotations.NotNull String key) {{ return null; }}
}}"#
    );
    let caller = format!(
        r#"package tester;
class Caller {{
    int use(Wide w) {{
        String value = w.get({numbers}null);
        String fromLast = w.last({numbers}null);
        return value.length() + fromLast.length();
    }}
}}"#
    );
    let (_root, engine) = workspace(&[("Wide.java", &service), ("Caller.java", &caller)])?;
    let rows = findings(&engine, "Caller", "warning").await?;
    ensure!(!rows.iter().any(|r| r["severity"] == "ERROR"), "{rows:?}");
    let flow: Vec<_> = rows
        .iter()
        .filter(|r| r["inspectionId"] == "DataFlowIssue")
        .collect();
    ensure!(flow.len() == 3, "{rows:?}");
    for (line, fragment) in [(4, "Passing 'null'"), (6, "length")] {
        ensure!(
            rows.iter().any(|r| r["inspectionId"] == "DataFlowIssue"
                && r["line"] == line
                && r["description"]
                    .as_str()
                    .is_some_and(|d| d.contains(fragment))),
            "{rows:?}"
        );
    }
    Ok(())
}
