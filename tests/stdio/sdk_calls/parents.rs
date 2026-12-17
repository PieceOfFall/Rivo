//! The short-name pass for a qualified call sees the SDK. A project-only
//! symbol search cannot discard a method based on an out-of-scope super.
use super::{Client, Result, fs, json};
use serde_json::Value;
use std::{path::Path, process::Command};

fn fixture(project: &Path) -> Result<()> {
    for (index, declaration) in [
        "class ProbeNode",
        "class ProbeNode extends Root",
        "class ProbeNode implements Named",
        "interface ProbeNode",
        "interface ProbeNode extends Named",
        "class ProbeNode extends Object",
    ]
    .into_iter()
    .enumerate()
    {
        let dir = project.join(format!("slot{index}"));
        fs::create_dir_all(&dir)?;
        let mut input =
            format!("package slot{index}; class Root {{}} interface Named {{}} {declaration} {{\n");
        for (method, body) in [
            ("String toString()", "return \"id\";"),
            ("int hashCode()", "return 42;"),
            ("boolean equals(Object o)", "return this == o;"),
            ("boolean equals(ProbeNode x)", "return this == x;"),
            ("void checkProbeState()", ""),
        ] {
            input.push_str(&format!("public {method}"));
            if declaration.starts_with("interface") {
                input.push_str(";\n");
            } else {
                input.push_str(&format!(" {{ {body} }}\n"));
            }
        }
        fs::write(dir.join("ProbeNode.java"), input + "}")?;
    }
    Ok(())
}

fn target(client: &mut Client, id: i32, name: &str) -> Result<String> {
    let result = client.call(
        id,
        "analyze_calls",
        json!({
            "symbolFqn":name, "analysisKind":"OUTGOING_CALLS","depth":0,"timeout":60000,
        }),
    )?;
    Ok(result["content"][0]["text"].as_str().unwrap().to_owned())
}

fn project_hits(client: &mut Client, id: i32, query: &str, external: bool) -> Result<usize> {
    let result = client.call(
        id,
        "search_symbol",
        json!({
            "q":query, "include_external":external,
        }),
    )?;
    assert_ne!(result["isError"], true, "{result}");
    let value: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap())?;
    assert!(value.get("partialResultReason").is_none(), "{value}");
    Ok(value["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| {
            item["filePath"]
                .as_str()
                .unwrap()
                .ends_with("/ProbeNode.java")
        })
        .count())
}

#[test]
fn implicit_parent_requires_an_available_sdk() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fixture(dir.path())?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_rivo"));
    command.env("RIVO_JAVA_HOME", dir.path().join("missing"));
    let mut client = Client::start(dir.path(), &[], command)?;
    for (i, name) in ["toString()", "hashCode()", "equals(Object)"]
        .iter()
        .enumerate()
    {
        let text = target(
            &mut client,
            2 + i as i32,
            &format!("slot0.ProbeNode.{name}"),
        )?;
        assert_eq!(text.matches("  symbolFqn: ").count(), 6, "{text}");
    }
    assert_eq!(project_hits(&mut client, 6, "toString", true)?, 6);
    Ok(())
}

#[test]
fn qualified_calls_keep_the_full_hit_and_filter_overrides_from_the_short_name() -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    fixture(dir.path())?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_rivo"));
    command.env("RIVO_JAVA_HOME", jdk);
    let mut client = Client::start(dir.path(), &[], command)?;
    for i in 0..6 {
        let text = target(&mut client, 2 + i, &format!("slot{i}.ProbeNode.toString()"))?;
        assert_eq!(
            text,
            format!("└─ + toString() [filePath=\"slot{i}/ProbeNode.java\", treePath=[]]")
        );
    }
    for (id, name) in [(8, "hashCode()"), (9, "equals(Object)")] {
        let text = target(&mut client, id, &format!("slot0.ProbeNode.{name}"))?;
        assert!(text.contains("slot0/ProbeNode.java"), "{text}");
    }
    for (id, name, n) in [
        (10, "slot0.ProbeNode.equals(ProbeNode)", 6),
        (11, "slot0.ProbeNode.checkProbeState()", 6),
        (12, "ProbeNode.toString()", 6),
        (13, "slot0.ProbeNode.equals", 7),
    ] {
        let text = target(&mut client, id, name)?;
        assert_eq!(text.matches("  symbolFqn: ").count(), n, "{text}");
    }
    assert_eq!(project_hits(&mut client, 14, "toString", false)?, 6);
    assert_eq!(project_hits(&mut client, 15, "toString", true)?, 0);
    assert_eq!(
        project_hits(&mut client, 16, "ProbeNode.toString", true)?,
        6
    );
    assert_eq!(
        project_hits(&mut client, 17, "ProbeNode#toString", true)?,
        6
    );
    Ok(())
}
