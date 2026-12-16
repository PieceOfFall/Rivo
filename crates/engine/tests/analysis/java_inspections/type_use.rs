//! JDK 8 places outer dimensions before element-type annotations in type paths.
use super::{findings, workspace};
use anyhow::{Result, ensure};
use rivo_engine::{Config, Engine};
use serde_json::Value;

const TYPES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/inspections/type_use/nulls/Types.java"
));

async fn diagnostics(body: &str, enhanced: bool) -> Result<Vec<Value>> {
    let code = format!(
        "package tester; public class Use {{ public static int run(String[] args) {{ {body} }} }}"
    );
    let declarations = TYPES.replace("package nulls;", "package tester;");
    let (root, engine) = workspace(&[("Types.java", &declarations), ("Use.java", &code)])?;
    let engine = if enhanced {
        Engine::new(
            &[root.path().into()],
            Config {
                enhanced: true,
                ..Default::default()
            },
        )?
    } else {
        engine
    };
    let mut rows = findings(&engine, "Use", "warning").await?;
    ensure!(
        !rows.iter().any(|p| p["severity"] == "ERROR"),
        "{body}: {rows:?}"
    );
    rows.retain(|p| {
        matches!(
            p["inspectionId"].as_str(),
            Some("DataFlowIssue" | "ConstantValue")
        )
    });
    Ok(rows)
}

#[tokio::test]
async fn java8_type_paths_distinguish_nullable_arrays_and_nullable_elements() -> Result<()> {
    for body in [
        "return Types.elements().length;",
        "return Types.elementsOnly().length;",
        "return Types.cells().length;",
        "return Types.trailingElements().length;",
        "return Types.names().size();",
        "return Types.read(null);",
        "return Types.readMatrix(null);",
        "return Types.values()==null?1:0;",
        "String[] a=Types.array(); if(a==null) return 0; return a.length;",
    ] {
        for mode in [false, true] {
            let rows = diagnostics(body, mode).await?;
            ensure!(rows.is_empty(), "{body}: {rows:?}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn java8_explicit_outer_annotations_apply_to_the_call_result_or_parameter() -> Result<()> {
    for (body, fragment) in [
        (
            "return Types.qualified().length();",
            "Method invocation 'length' may",
        ),
        (
            "return Types.array().length;",
            "Dereference of 'Types.array()' may",
        ),
        (
            "return Types.outerOnly()[0].length();",
            "Array access 'Types.outerOnly()[0]' may",
        ),
        (
            "return Types.table()[0].length;",
            "Array access 'Types.table()[0]' may",
        ),
        (
            "return Types.numbers().length;",
            "Dereference of 'Types.numbers()' may",
        ),
        ("return Types.count(null);", "Passing 'null' argument"),
        (
            "String[] a=Types.array(); return a.length;",
            "Dereference of 'a' may",
        ),
        (
            "return Types.required()==null?1:0;",
            "Condition 'Types.required()==null' is always 'false'",
        ),
        (
            "String[] a=Types.required(); return a==null?1:0;",
            "Condition 'a==null' is always 'false'",
        ),
    ] {
        for mode in [false, true] {
            let rows = diagnostics(body, mode).await?;
            ensure!(
                rows.len() == 1
                    && rows[0]["description"]
                        .as_str()
                        .unwrap()
                        .starts_with(fragment),
                "{body}: {rows:?}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn enhanced_java8_reports_element_use_and_postfix_array_annotations() -> Result<()> {
    for (body, fragment) in [
        (
            "return Types.elements()[0].length();",
            "Method invocation 'length' may",
        ),
        (
            "return Types.elementsOnly()[0].length();",
            "Method invocation 'length' may",
        ),
        (
            "return Types.rows()[0].length;",
            "Dereference of 'Types.rows()[0]' may",
        ),
        (
            "return Types.cells()[0][0].length();",
            "Method invocation 'length' may",
        ),
        (
            "return Types.trailing().length;",
            "Dereference of 'Types.trailing()' may",
        ),
        ("return Types.countMore(null);", "Passing 'null' argument"),
        (
            "String[] a=Types.elements(); String[] b=a; return b[0].length();",
            "Method invocation 'length' may",
        ),
        (
            "String[][] a=Types.cells(); String[] b=a[0]; return b[0].length();",
            "Method invocation 'length' may",
        ),
        (
            "String s=Types.elements()[0]; return s.length();",
            "Method invocation 'length' may",
        ),
    ] {
        let plain = diagnostics(body, false).await?;
        ensure!(plain.is_empty(), "{body}: {plain:?}");
        let extra = diagnostics(body, true).await?;
        ensure!(
            extra.len() == 1
                && extra[0]["description"]
                    .as_str()
                    .unwrap()
                    .starts_with(fragment),
            "{body}: {extra:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn enhanced_java8_checks_guards_and_local_reassignments_before_array_reads() -> Result<()> {
    for body in [
        "String s=Types.elements()[0]; if(s==null) return 0; return s.length();",
        "String[] a=Types.elements(); a=args; return a[0].length();",
        "String[] a=Types.elements(); a[0]=\"ok\"; return a[0].length();",
        "String[] a=Types.elements(); String[] b=a; a[0]=\"ok\"; return b[0].length();",
    ] {
        let extra = diagnostics(body, true).await?;
        ensure!(extra.is_empty(), "{body}: {extra:?}");
    }
    for body in [
        "String[] a=Types.elements(); a[1]=\"ok\"; return a[0].length();",
        "String[] a=Types.elements(); if(args.length>0) a[0]=\"ok\"; return a[0].length();",
    ] {
        let extra = diagnostics(body, true).await?;
        ensure!(
            extra.len() == 1
                && extra[0]["description"]
                    .as_str()
                    .unwrap()
                    .starts_with("Method invocation 'length' may"),
            "{body}: {extra:?}"
        );
    }
    Ok(())
}
