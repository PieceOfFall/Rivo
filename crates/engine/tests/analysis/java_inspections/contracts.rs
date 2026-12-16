//! Public Java 8 tests against the same declarations as the IDEA probes.
use super::{findings, workspace};
use anyhow::{Result, ensure};
use serde_json::Value;

const CONTRACTS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/inspections/contracts/nulls/Guard.java"
));

async fn warnings(body: &str) -> Result<Vec<Value>> {
    let code = format!(
        r#"package tester;
public class Use {{
    public static void main(String[] args) {{
        System.exit(run(args));
    }}
    static int run(String[] args) {{
        {body}
    }}
}}"#
    );
    let guard = CONTRACTS.replace("package nulls;", "package tester;");
    let (_root, engine) = workspace(&[("Guard.java", &guard), ("Use.java", &code)])?;
    let mut rows = findings(&engine, "Use", "warning").await?;
    for p in &rows {
        ensure!(p["severity"] != "ERROR", "{body}: {p}");
    }
    rows.retain(|p| {
        matches!(
            p["inspectionId"].as_str(),
            Some("DataFlowIssue" | "ConstantValue")
        )
    });
    Ok(rows)
}

async fn described(body: &str, id: &str, what: &str) -> Result<()> {
    let rows = warnings(body).await?;
    ensure!(
        rows.iter()
            .any(|p| p["inspectionId"] == id && p["description"] == what),
        "{body}: {rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn null_contracts_are_directional() -> Result<()> {
    for body in [
        "String s=args.length>1 ? null:args[0]; if (Guard.empty(s)) return 0; return s.length();",
        "String s=args.length>1 ? null:args[0]; if (Guard.isEmpty(s)) return 0; return s.length();",
        "String s=args.length>1 ? null:args[0]; return Guard.hasText(s) ? s.length():0;",
        "String s=args[0]; if (s==null) Guard.fail(); return s.length();",
        "String s=args[0]; if (s==null) Guard.fail(\"s\"); return s.length();",
        "String s=args[0]; Guard.state(s!=null && !s.isEmpty(), \"needed\"); return s.length();",
    ] {
        let rows = warnings(body).await?;
        ensure!(
            !rows.iter().any(|p| p["inspectionId"] == "DataFlowIssue"),
            "{body}: {rows:?}"
        );
    }
    for body in [
        "String s=args[0]; if(Guard.absent(s)) return s.length(); return 0;",
        "String s=args[0]; if(Guard.exists(s)) return 0; return s.length();",
        "String s=args[0]; Guard.missing(s); return s.length();",
        "String s=args[0]; Guard.reject(s!=null); return s.length();",
    ] {
        described(
            body,
            "DataFlowIssue",
            "Method invocation 'length' will produce 'NullPointerException'",
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn overloaded_and_conditional_contracts_apply_only_to_matching_arguments() -> Result<()> {
    for init in [
        "String s=args[0]; Guard.present(s);",
        "String s=args[0]; Guard.test(s!=null,\"s\");",
        "String s=args[0]; Guard.state(s!=null,\"s\");",
        "String s=args[0]; Guard.check(\"msg\",s);",
        "String s=args[0]; Guard.check(s,1);",
        "String s=args[0]; Guard.either(null,s);",
        "String s=Guard.trim(\"abc\");",
        "String s=Guard.defaulted(args[0]);",
        "String s=Guard.get(args[0]);",
        "String s=Guard.required(args[0]);",
    ] {
        described(
            &format!("{init} return s==null?0:1;"),
            "ConstantValue",
            "Condition 's==null' is always 'false'",
        )
        .await?;
    }
    for body in [
        "String a=args[0]; String b=args[1]; Guard.either(a,b); return a==null ? 1:0;",
        "String s=args[0]; if (Guard.empty(s)) return s.length(); return 0;",
        "String s=args[0]; if (!Guard.hasText(s)) return s.length(); return 0;",
        "String s=args[0]; return Guard.use(s);",
    ] {
        let rows = warnings(body).await?;
        ensure!(rows.is_empty(), "{body}: {rows:?}");
    }
    Ok(())
}

#[tokio::test]
async fn nullable_results_and_required_arguments_cross_the_call_boundary() -> Result<()> {
    for (body, message) in [
        (
            "return Guard.find(args[0]).length();",
            "Method invocation 'length' may produce 'NullPointerException'",
        ),
        (
            "String s=Guard.find(args[0]); return s.length();",
            "Method invocation 'length' may produce 'NullPointerException'",
        ),
        (
            "String s=null; return Guard.trim(s).length();",
            "Method invocation 'length' will produce 'NullPointerException'",
        ),
        (
            "return Guard.use(null);",
            "Passing 'null' argument to parameter annotated as non-null",
        ),
        (
            "String s=Guard.find(args[0]); return Guard.use(s);",
            "Argument 's' might be null",
        ),
        (
            "Guard.present(null); return args.length;",
            "The call to 'present' always fails, according to its method contracts",
        ),
    ] {
        described(body, "DataFlowIssue", message).await?;
    }
    Ok(())
}

#[tokio::test]
async fn chain_receivers_do_not_inherit_the_result_of_inner_calls() -> Result<()> {
    for body in [
        "return Guard.find(args[0]).trim().length();",
        "String s=Guard.find(args[0]).trim(); return s.length();",
    ] {
        let rows = warnings(body).await?;
        ensure!(
            rows.len() == 1
                && rows[0]["description"]
                    == "Method invocation 'trim' may produce 'NullPointerException'",
            "{body}: {rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn unknown_annotation_types_and_malformed_contracts_give_no_fact() -> Result<()> {
    let code = "package tester; public class Use { static int run(String s){ Other.check(s); return s==null ? 0:1; }}";
    for rule in [
        r#"@Contract("null -> fail")"#,
        r#"@org.jetbrains.annotations.Contract("null -> fail; null -> invalid")"#,
        r#"@org.jetbrains.annotations.Contract("_, null -> fail")"#,
    ] {
        let helper = format!(
            r#"package tester;
@interface Contract {{ String value(); }}
class Other {{ {rule} static void check(Object arg){{}} }}
"#
        );
        let (_root, engine) = workspace(&[("Other.java", &helper), ("Use.java", code)])?;
        let rows = findings(&engine, "Use", "warning").await?;
        ensure!(
            !rows
                .iter()
                .any(|row| row["inspectionId"] == "ConstantValue"),
            "{rule}: {rows:?}"
        );
    }
    Ok(())
}
