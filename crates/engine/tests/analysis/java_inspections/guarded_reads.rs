//! A guard applies to the same stable read, not every call with that name.
use super::{findings, workspace};
use anyhow::{Result, ensure};
use serde_json::Value;

const HOLDER: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/inspections/getters/Holder.java"
));

async fn risks(code: &str) -> Result<Vec<Value>> {
    let source = format!(
        "package nulls; class User {{ int use(Holder h, Holder other, String[] args) {{ {code} }} }}"
    );
    let (_root, engine) = workspace(&[("User.java", &source), ("Holder.java", HOLDER)])?;
    let rows = findings(&engine, "User", "warning").await?;
    ensure!(
        !rows.iter().any(|r| r["severity"] == "ERROR"),
        "{code}: {rows:?}"
    );
    Ok(rows
        .into_iter()
        .filter(|r| {
            matches!(
                r["inspectionId"].as_str(),
                Some("DataFlowIssue" | "ConstantValue")
            )
        })
        .collect())
}

#[tokio::test]
async fn java8_guarded_getters_follow_identity_on_normal_completion() -> Result<()> {
    for code in [
        "if (h.getName() == null) return 0; return h.getName().length();",
        "if (null != h.read()) return h.read().length(); return 0;",
        "return h.get() == null ? 0 : h.get().length();",
        "if (h.trim() == null) return 0; return h.trim().length();",
        "if (Holder.getShared() == null) return 0; return Holder.getShared().length();",
        "Holder alias=h; if (h.getName()==null) return 0; return alias.getName().length();",
        "if (h.getInitial()==null) return 0; h.clear(); return h.getInitial().length();",
        "if (java.util.Objects.isNull(h.getName())) return 0; return h.getName().length();",
        "java.util.Objects.requireNonNull(h.getName()); return h.getName().length();",
        "return h.getName()!=null && h.getName().isEmpty() ? 1:0;",
        "return h.getName()==null || h.getName().isEmpty() ? 1:0;",
        "assert h.getName()!=null; return h.getName().length();",
        "if(h.getName()==null)return 0;for(String a:args) if(h.getName().equals(a))return 1;return 0;",
    ] {
        let rows = risks(code).await?;
        ensure!(rows.is_empty(), "{code}: {rows:?}");
    }
    Ok(())
}

#[tokio::test]
async fn java8_other_receivers_state_changes_and_unstable_reads_stay_nullable() -> Result<()> {
    for code in [
        "if (h.getName()==null) return 0; return other.getName().length();",
        "if (h.getName()==null) return 0; h=other; return h.getName().length();",
        "if (h.getName()==null) return 0; h.clear(); return h.getName().length();",
        "if (h.getName()==null) return 0; Holder a=h; a.clear(); return h.getName().length();",
        "if (h.getName()==null) return 0; Holder.change(h); return h.getName().length();",
        "if (h.getName()==null) return 0; return h.read().length();",
        "if (h.get()==null) return 0; return h.get(1).length();",
        "if (h.take()==null) return 0; return h.take().length();",
        "if (h.getPending()==null) return 0; return h.getPending().length();",
        "if (args.length>0 && h.getName()==null) return 0; return h.getName().length();",
        "if (h.getName()==null) return 0; for(String a:args) if(a.isEmpty()) h.clear(); return h.getName().length();",
        "if(h.getName()==null)return 0;java.util.function.IntSupplier f=()->h.getName().length();return f.getAsInt();",
    ] {
        let rows = risks(code).await?;
        ensure!(
            rows.len() == 1 && rows[0]["inspectionId"] == "DataFlowIssue",
            "{code}: {rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn java8_repeated_guards_preserve_definite_null_and_dereference_facts() -> Result<()> {
    for (code, expected) in [
        (
            "if(h.getName()!=null)return 0; return h.getName().length();",
            "will produce",
        ),
        (
            "if(h.getName()==null)return 0; if(h.getName()==null)return 1; return 2;",
            "always 'false'",
        ),
        (
            "int a=h.getName().length(); return a+h.getName().length();",
            "may produce",
        ),
    ] {
        let rows = risks(code).await?;
        ensure!(
            rows.len() == 1 && rows[0]["description"].as_str().unwrap().contains(expected),
            "{code}: {rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn duplicate_guard_requires_two_observable_reads_of_the_same_receiver() -> Result<()> {
    for (first, gap, second, expected) in [
        ("h.getName()", "", "h.getName()", 2),
        ("h.getName()", "h.clear();", "h.getName()", 0),
        ("h.getName()", "", "other.getName()", 0),
        ("h.take()", "", "h.take()", 0),
        ("h.getPending()", "", "h.getPending()", 0),
        ("h.getName()", "", "h.read()", 0),
    ] {
        let src = format!(
            "package nulls; class User {{ int use(Holder h, Holder other) {{ if({first}==null)return 0; {gap} if({second}==null)return 1; return 2; }} }}"
        );
        let (_root, engine) = workspace(&[("User.java", &src), ("Holder.java", HOLDER)])?;
        let rows = findings(&engine, "User", "warning").await?;
        let count = rows
            .iter()
            .filter(|r| r["inspectionId"] == "DuplicateCondition")
            .count();
        ensure!(count == expected, "{src}: {rows:?}");
    }
    Ok(())
}
