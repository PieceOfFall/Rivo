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

fn contracts(file: &str, source: &str, expected: &[(&str, Option<&str>)]) -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join(".idea"))?;
    fs::write(
        dir.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17" project-jdk-name="temurin21" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    let folder = source
        .lines()
        .next()
        .unwrap()
        .trim_start_matches("package ")
        .trim_end_matches(';');
    let path = format!("src/{folder}/{file}.java");
    fs::create_dir_all(dir.path().join("src").join(folder))?;
    fs::write(dir.path().join(&path), source)?;
    let mut mcp = Client::new(dir.path(), &[])?;
    let mut different = Vec::new();
    for (i, &(name, expected)) in expected.iter().enumerate() {
        let (row, col) = source
            .lines()
            .enumerate()
            .find_map(|(n, line)| {
                line.find(&format!(" {name}("))
                    .map(|offset| (n + 1, offset + 2))
            })
            .unwrap_or_else(|| panic!("{name} not found"));
        let reply = mcp.call(
            i as i32 + 2,
            "get_symbol_info",
            json!({"filePath":path,"line":row,"column":col}),
        )?;
        assert_ne!(reply["isError"], true, "{reply}");
        let doc = reply["structuredContent"]["documentation"]
            .as_str()
            .unwrap()
            .replace('\u{a0}', " ");
        assert!(doc.contains(&format!("{name}(")), "{doc}");
        let actual = doc
            .split_once("_@Contract(")
            .map(|(_, s)| s.split_once(")_[").expect(&doc).0);
        if actual != expected {
            different.push(format!("{name}: {actual:?}, expected {expected:?}"));
        }
    }
    assert!(different.is_empty(), "{}", different.join("\n"));
    Ok(())
}

const PURE: Option<&str> = Some("pure = true");
const WRITES_THIS: Option<&str> = Some("mutates = \"this\"");

#[test]
fn mutation_signatures_distinguish_locals_from_fields_across_branches() -> Result<()> {
    contracts(
        "Flow",
        SOURCE,
        &[
            ("choose", PURE),
            ("nested", WRITES_THIS),
            ("unchanged", PURE),
            ("finalWrite", PURE),
            ("dropped", PURE),
            (
                "guarded",
                Some("value = \"null -> fail; !null -> param1\", pure = true"),
            ),
            ("branch", PURE),
            ("partial", PURE),
            ("otherScope", WRITES_THIS),
            ("loop", PURE),
            ("dereferenced", Some("value = \"_ -> param1\", pure = true")),
            (
                "maybeDereferenced",
                Some("value = \"_, _ -> param1\", pure = true"),
            ),
            ("overwritten", PURE),
            ("indirect", PURE),
            ("assignedTwice", PURE),
            ("compound", PURE),
            ("readField", WRITES_THIS),
            ("after", PURE),
        ],
    )
}

#[test]
fn contracts_combine_mutation_evidence_and_one_resolved_call() -> Result<()> {
    let conditional = Some("value = \"null -> fail; !null -> param1\", pure = true");
    let fresh = Some("value = \" -> new\", pure = true");
    let fails = Some("value = \"_ -> fail\", pure = true");
    contracts(
        "Purity",
        include_str!("../fixtures/navigation/returns/Purity.java"),
        &[
            ("testRead", PURE),
            ("testReadVolatile", None),
            ("testWrite", WRITES_THIS),
            ("testVoid", PURE),
            ("testChange", WRITES_THIS),
            ("testStatic", None),
            ("testElement", None),
            ("testParameter", None),
            ("testRebound", PURE),
            ("testLocalArray", PURE),
            ("testFail", fails),
            ("testFailMessage", fails),
            (
                "testConditional",
                Some("value = \"false -> fail\", pure = true"),
            ),
            ("testAbs", PURE),
            ("testText", PURE),
            ("testObject", fresh),
            ("testList", fresh),
            ("testWithNull", conditional),
            ("testWithNullCheck", conditional),
            (
                "testIgnoredCall",
                Some("value = \"_ -> param1\", pure = true"),
            ),
            ("testDelegate", PURE),
            ("testRecursive", PURE),
            ("testTwo", None),
        ],
    )
}

#[test]
fn signature_respects_light_tree_field_classification_before_call_resolution() -> Result<()> {
    contracts(
        "Mutation",
        include_str!("../fixtures/navigation/returns/Mutation.java"),
        &[
            ("own", WRITES_THIS),
            ("other", None),
            ("local", WRITES_THIS),
            ("readFlag", Some("value = \"_ -> param1\", pure = true")),
            ("readThis", PURE),
            ("readPeer", PURE),
            ("arrayAlias", None),
            ("arrayRewritten", None),
            ("arrayFresh", PURE),
            ("arrayList", None),
            ("arrayField", None),
            ("locked", PURE),
            ("fluent", Some("value = \" -> this\", mutates = \"this\"")),
            ("delegatesOwn", WRITES_THIS),
            ("delegatesOther", None),
            ("callsTwice", None),
            ("overloaded", PURE),
            ("overloadedString", WRITES_THIS),
            ("throwsOnly", Some("value = \" -> fail\", pure = true")),
            ("localClass", PURE),
            ("deferred", PURE),
            ("callStatic", None),
            ("shadowedLibrary", None),
            ("localMath", None),
        ],
    )
}

const DELEGATES: &str = include_str!("../fixtures/navigation/returns/Delegates.java");

#[test]
fn delegation_uses_the_resolved_declaration_and_the_selected_overload() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = "src/reference/Delegates.java";
    fs::create_dir_all(dir.path().join("src/reference"))?;
    fs::write(dir.path().join(path), DELEGATES)?;
    let mut mcp = Client::new(dir.path(), &[])?;
    for (i, name) in [
        "reflective",
        "direct",
        "viaArgs",
        "sameName",
        "maybeNull",
        "identity",
        "identityWithMessage",
        "lazyMessage",
        "custom",
        "viaLeft",
    ]
    .into_iter()
    .enumerate()
    {
        let (row, col) = DELEGATES
            .lines()
            .enumerate()
            .find_map(|(n, line)| {
                line.find(&format!(" {name}("))
                    .map(|offset| (n + 1, offset + 2))
            })
            .unwrap();
        let reply = mcp.call(
            i as i32 + 2,
            "get_symbol_info",
            json!({"filePath":path,"line":row,"column":col}),
        )?;
        assert_ne!(reply["isError"], true, "{reply}");
        let doc = reply["structuredContent"]["documentation"]
            .as_str()
            .unwrap();
        let (head, _) = doc.split_once(&format!("{name}(")).expect(doc);
        assert_eq!(head.contains("_@NotNull_"), i < 3, "{doc}");
        assert!(!head.contains("_@Nullable_"), "{doc}");
    }
    Ok(())
}

#[test]
fn require_non_null_distinguishes_the_supplier_and_custom_overloads() -> Result<()> {
    let checked = Some("value = \"null -> fail; !null -> param1\", pure = true");
    contracts(
        "Delegates",
        DELEGATES,
        &[
            ("reflective", None),
            ("direct", None),
            ("viaArgs", None),
            ("sameName", None),
            ("maybeNull", Some("\"_, true -> null; _, false -> !null\"")),
            ("identity", checked),
            ("identityWithMessage", checked),
            ("lazyMessage", Some("\"null -> fail; !null -> param1\"")),
            ("custom", PURE),
            ("viaLeft", Some("\"true, _, _ -> !null\"")),
        ],
    )
}

fn method_info(
    client: &mut Client,
    request: i32,
    path: &str,
    source: &str,
    name: &str,
) -> Result<String> {
    let (row, col) = source
        .lines()
        .enumerate()
        .find_map(|(row, line)| {
            line.find(&format!(" {name}("))
                .map(|column| (row + 1, column + 2))
        })
        .unwrap_or_else(|| panic!("No method {name}"));
    let reply = client.call(
        request,
        "get_symbol_info",
        json!({"filePath":path,"line":row,"column":col}),
    )?;
    assert_ne!(reply["isError"], true, "{reply}");
    let doc = reply["structuredContent"]["documentation"]
        .as_str()
        .unwrap()
        .replace('\u{a0}', " ");
    assert!(doc.contains(&format!("{name}(")), "{doc}");
    Ok(doc)
}

fn annotations(doc: &str) -> Vec<&str> {
    doc.split("_@")
        .skip(1)
        .map(|part| part.split_once("_[").expect(doc).0)
        .collect()
}

#[test]
fn delegation_names_are_merged_before_nullability_is_published() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = "src/reference/Branches.java";
    let source = include_str!("../fixtures/navigation/returns/Branches.java");
    fs::create_dir_all(dir.path().join("src/reference"))?;
    fs::write(dir.path().join(path), source)?;
    let mut client = Client::new(dir.path(), &[])?;
    let expected: &[(&str, &[&str])] = &[
        ("current", &["Contract(value = \" -> this\", pure = true)"]),
        ("type", &["Contract(pure = true)"]),
        ("buildStream", &["Contract(\"_ -> !null\")"]),
        ("different", &["Contract(\"_, _, _ -> !null\")"]),
        ("same", &["NotNull"]),
        ("mixed", &["Contract(pure = true)", "NotNull"]),
        (
            "nullable",
            &["Contract(value = \"true, _ -> !null; false, _ -> null\", pure = true)"],
        ),
        ("disjoint", &["Contract(\"_, _, _ -> !null\")"]),
        ("writes", &[]),
        (
            "uncertain",
            &["Contract(value = \"true, _ -> null; false, _ -> param2\", pure = true)"],
        ),
        ("cast", &["Contract(value = \"_ -> param1\", pure = true)"]),
    ];
    for (i, &(name, expected)) in expected.iter().enumerate() {
        let doc = method_info(&mut client, i as i32 + 2, path, source, name)?;
        assert_eq!(annotations(&doc), expected, "{doc}");
    }
    Ok(())
}
