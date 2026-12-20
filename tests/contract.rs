//! Compare our public, strict tool declarations with runtime metadata taken
//! from IDEA. Behavior is verified separately by the domain integration tests.
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn without_docs(v: &mut Value) {
    match v {
        Value::Object(map) => {
            if map.get("description").is_some_and(Value::is_string) {
                map.remove("description");
            }
            for item in map.values_mut() {
                without_docs(item);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(without_docs),
        _ => {}
    }
}

#[test]
fn every_exposed_strict_tool_matches_the_pinned_wire_schema() -> Result<()> {
    let expected: Value =
        serde_json::from_str(include_str!("../crates/engine/protocol/idea/2026.3.1.json"))?;
    assert_eq!(expected["schemas"].as_object().unwrap().len(), 91);
    let dir = tempfile::tempdir()?;
    let engine = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Autonomous,
            database_write: true,
            ..Config::default()
        },
    )?;
    let mut errors = vec![];
    let mut names = BTreeSet::new();
    for tool in engine.descriptors() {
        let name = tool["name"].as_str().unwrap().to_string();
        let mut our = tool["inputSchema"].clone();
        without_docs(&mut our);
        let target = &expected["schemas"][&name];
        if &our != target {
            errors.push(format!(
                "{name} mismatch\nexpected {target}\nreceived {our}"
            ));
        }
        assert_eq!(
            tool["outputSchema"], expected["outputs"][&name],
            "{name} output"
        );
        assert_eq!(
            tool["annotations"], expected["annotations"][&name],
            "{name} annotations"
        );
        assert!(names.insert(name));
    }
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    let non_ui: BTreeSet<_> = expected["schemas"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|name| {
            !matches!(
                name.as_str(),
                "open_file_in_editor" | "get_all_open_file_paths"
            )
        })
        .cloned()
        .collect();
    assert_eq!(
        names, non_ui,
        "Strict mode must expose every non-UI tool, without extras"
    );
    for required in [
        "get_symbol_info",
        "search_symbol",
        "read_file",
        "analyze_calls",
        "execute_terminal_command",
        "convert_java_to_kotlin",
        "create_database_connection",
        "edit_database_connection",
        "test_database_connection",
        "list_database_connections",
    ] {
        assert!(names.contains(required), "missing {required}");
    }
    Ok(())
}

#[tokio::test]
async fn same_project_as_reference_produces_identical_navigation_results() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src/demo");
    std::fs::create_dir_all(&src)?;
    std::fs::write(
        src.join("A.java"),
        "package demo;\nclass A {\n    /** get message */\n    String msg() { return \"ok\"; }\n    void run() { msg(); msg(); }\n}\n",
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    for (name, args, expected) in [
        (
            "search_symbol",
            json!({"q":"demo.A.msg"}),
            json!({"items":[{"filePath":"src/demo/A.java","startLine":3,"startColumn":5,"endLine":4,"endColumn":34}]}),
        ),
        (
            "search_symbol",
            json!({"q":"A"}),
            json!({"items":[{"filePath":"src/demo/A.java","startLine":2,"startColumn":1,"endLine":6,"endColumn":2}]}),
        ),
        (
            "read_file",
            json!({"file_path":"src/demo/A.java","offset":2,"limit":2}),
            json!("L2: class A {\n…4 lines truncated…\nL7: "),
        ),
        (
            "analyze_calls",
            json!({"symbolFqn":"demo.A.msg","analysisKind":"INCOMING_CALLS"}),
            json!(
                "└─ + msg() [filePath=\"src/demo/A.java\", treePath=[]]\n   └─ run() [2 usages, filePath=\"src/demo/A.java\", treePath=[\"demo.A.run()\"]]"
            ),
        ),
        (
            "get_symbol_info",
            json!({"filePath":"src/demo/A.java","line":5,"column":19}),
            json!({"symbolInfo":{"name":"msg","declarationText":"<…>\n    /** get message */\n    String msg() { return \"ok\"; }\n    void run() { msg(); msg(); }\n<…>","declarationFile":"src/demo/A.java","declarationLine":4,"language":"Java"},"documentation":"[\u{60}demo.A\u{60}](psi_element://demo.A)\nString\u{a0}msg()\nget message"}),
        ),
    ] {
        assert_eq!(
            engine.call(name, args, Default::default()).await?,
            expected,
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn the_alignment_map_covers_each_strict_tool_once() -> Result<()> {
    let contract: Value =
        serde_json::from_str(include_str!("../crates/engine/protocol/idea/2026.3.1.json"))?;
    let mut remaining: BTreeSet<_> = contract["schemas"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    for name in ["open_file_in_editor", "get_all_open_file_paths"] {
        assert!(remaining.remove(name));
    }
    for row in include_str!("../docs/research/idea-tool-map.md").lines() {
        let Some((_, tools)) = row.split_once(" | `") else {
            continue;
        };
        for tool in tools.trim_end_matches(" |").split_whitespace() {
            let name = tool.trim_matches('`');
            assert!(remaining.remove(name), "Unexpected or repeated tool {name}");
        }
    }
    assert!(remaining.is_empty(), "Missing tools in map: {remaining:?}");
    Ok(())
}
