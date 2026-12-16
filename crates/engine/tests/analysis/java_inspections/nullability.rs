//! IDE warnings through both public tools, with a Java 8 project and real
//! UTF-16 columns. Formatting of the generated source is deliberate.
use super::{findings, workspace};
use anyhow::Result;
use serde_json::{Value, json};
use std::fs;

fn source(body: &str) -> String {
    format!(
        "package tester;\npublic class Inspect {{\n    public static void main(String[] args) {{\n        System.exit(run(args));\n    }}\n    static int run(String[] args) {{\n        {}\n    }}\n}}\n",
        body.replace('\n', "\n        ")
    )
}

async fn inspect(body: &str, wanted: &str) -> Result<Vec<Value>> {
    let code = source(body);
    let (_root, engine) = workspace(&[("Inspect.java", &code)])?;
    let batch = findings(&engine, "Inspect", "warning").await?;
    let strong = findings(&engine, "Inspect", "strong_warning").await?;
    let one = engine
        .call(
            "get_file_problems",
            json!({"filePath":"src/tester/Inspect.java","errorsOnly":false}),
            Default::default(),
        )
        .await?;
    let problems: Vec<_> = batch
        .into_iter()
        .filter(|row| row["inspectionId"] == wanted)
        .collect();
    for p in &problems {
        let weak =
            wanted == "ConstantValue" && p["description"].as_str().unwrap().starts_with("Value '");
        let expected = if weak { "WEAK WARNING" } else { "WARNING" };
        assert_eq!(p["severity"], expected, "{body}");
        assert_eq!(strong.contains(p), !weak, "{body}: {strong:?}");
        let row = json!({"description":p["description"],"severity":expected,
            "lineContent":p["lineText"],"line":p["line"],"column":p["column"]});
        assert!(
            one["errors"].as_array().unwrap().contains(&row),
            "{body}: {one}"
        );
    }
    assert!(
        findings(&engine, "Inspect", "error").await?.is_empty(),
        "{body}"
    );
    Ok(problems)
}

async fn expect(body: &str, rule: &str, at: &str, msg: &str) -> Result<()> {
    let problems = inspect(body, rule).await?;
    assert_eq!(problems.len(), 1, "{body}: {problems:?}");
    let code = source(body);
    let before = &code[..code.rfind(at).unwrap()];
    assert_eq!(
        problems[0]["line"],
        before.matches('\n').count() + 1,
        "{body}"
    );
    assert_eq!(
        problems[0]["column"],
        before.rsplit('\n').next().unwrap().encode_utf16().count() + 1,
        "{body}"
    );
    assert_eq!(problems[0]["description"], msg, "{body}");
    Ok(())
}

const DATA: &str = "DataFlowIssue";
const CONSTANT: &str = "ConstantValue";

mod access;
mod paths;
mod profiles;
