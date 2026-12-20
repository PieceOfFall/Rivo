use super::{Client, Result, json};
use std::fs;

const SOURCE: &str = include_str!("../fixtures/navigation/returns/Flow.java");

#[test]
fn self_references_see_the_value_before_the_assignment_and_keep_the_server_alive() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = "src/flow/Flow.java";
    fs::create_dir_all(dir.path().join("src/flow"))?;
    fs::write(dir.path().join(path), SOURCE)?;
    let mut mcp = Client::new(dir.path(), &[])?;
    // Return annotations and inferred parameter annotations have different lifetimes.
    let cases = [
        ("choose", None, 0),
        ("nested", None, 0),
        ("unchanged", Some("NotNull"), 0),
        ("finalWrite", Some("NotNull"), 0),
        ("dropped", Some("Nullable"), 0),
        ("guarded", Some("NotNull"), 0),
        ("branch", Some("NotNull"), 0),
        ("partial", None, 0),
        ("otherScope", Some("NotNull"), 0),
        ("loop", None, 0),
        ("dereferenced", Some("NotNull"), 1),
        ("maybeDereferenced", None, 0),
        ("overwritten", None, 1),
        ("indirect", Some("NotNull"), 0),
        ("assignedTwice", Some("NotNull"), 0),
        ("compound", Some("NotNull"), 0),
        ("readField", Some("NotNull"), 0),
        ("after", Some("NotNull"), 0),
    ];
    for (i, (name, result, params)) in cases.into_iter().enumerate() {
        let (row, column) = SOURCE
            .lines()
            .enumerate()
            .find_map(|(row, line)| line.find(&format!("{name}(")).map(|col| (row + 1, col + 1)))
            .unwrap();
        let reply = mcp.call(
            i as i32 + 2,
            "get_symbol_info",
            json!({"filePath":path, "line":row, "column":column}),
        )?;
        assert_ne!(reply["isError"], true, "{reply}");
        let doc = reply["structuredContent"]["documentation"]
            .as_str()
            .unwrap();
        let (head, tail) = doc.split_once(&format!("{name}(")).expect(doc);
        assert_eq!(
            head.contains("_@NotNull_"),
            result == Some("NotNull"),
            "{doc}"
        );
        assert_eq!(
            head.contains("_@Nullable_"),
            result == Some("Nullable"),
            "{doc}"
        );
        assert_eq!(tail.matches("_@NotNull_").count(), params, "{doc}");
    }
    Ok(())
}

#[test]
fn both_arms_can_share_a_long_chain_of_earlier_values() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = "src/Chain.java";
    fs::create_dir_all(dir.path().join("src"))?;
    let header = "final class Chain { static String choose(boolean b) {";
    let source = format!(
        "{header}\nString s = \"start\";\n{}return s;\n}} }}",
        "s = b ? s : s;\n".repeat(2048)
    );
    fs::write(dir.path().join(path), source)?;
    let mut mcp = Client::new(dir.path(), &[])?;
    let reply = mcp.call(
        2,
        "get_symbol_info",
        json!({"filePath":path, "line":1, "column":header.find("choose").unwrap()+1}),
    )?;
    assert_ne!(reply["isError"], true, "{reply}");
    let doc = reply["structuredContent"]["documentation"]
        .as_str()
        .unwrap();
    let (head, _) = doc.split_once("choose(").expect(doc);
    assert!(head.contains("_@NotNull_"), "{doc}");
    Ok(())
}
