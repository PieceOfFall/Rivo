//! IDEA's documentation and super-signature searches are independent.
use super::{Engine, Result, fs, json, markup::setup};
use std::sync::Arc;

const CASES: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/Cases.java");
const EXTRA: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/Extra.java");
const LIBRARY: &str =
    include_str!("../../../../../tests/fixtures/navigation/javadoc/LibraryChild.java");

async fn query(
    engine: &Arc<Engine>,
    file: &str,
    source: &str,
    owner: &str,
    method: &str,
) -> Result<String> {
    let mut inside = false;
    let (line, col) = source
        .lines()
        .enumerate()
        .find_map(|(i, s)| {
            if !s.starts_with(' ') && s.ends_with('{') {
                inside = s
                    .split_whitespace()
                    .any(|word| word.split('<').next() == Some(owner));
            }
            if !inside || !s.contains("// probe") || !s.contains(method) {
                return None;
            }
            Some((i + 1, s.find('(')?))
        })
        .unwrap_or_else(|| panic!("missing declaration: {owner}.{method}"));
    let doc = engine
        .call(
            "get_symbol_info",
            json!({"filePath":format!("src/check/{file}.java"),"line":line,"column":col}),
            Default::default(),
        )
        .await?;
    Ok(doc["documentation"].as_str().unwrap().to_owned())
}

fn method_links(text: &str) -> Vec<&str> {
    text.split("](psi_element://")
        .skip(1)
        .filter_map(|s| s.split_once(") in ").map(|(target, _)| target))
        .filter(|target| target.contains('#') && !target.contains('\n'))
        .collect()
}

#[tokio::test]
async fn documentation_walks_the_superclass_first_then_interfaces_in_source_order() -> Result<()> {
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Cases.java"), CASES)?;
    for (owner, from, methods) in [
        ("Child", "Parent", "Parent"),
        ("ChildPartial", "Grand", "Partial"),
        ("ChildWithBoth", "Parent", "Alpha Zulu Parent"),
        ("Ahead", "Grand", "Grand TopAgain Zulu"),
        ("InheritedInterfaces", "Zulu", "Alpha Zulu"),
        ("Reversed", "Alpha", "Alpha Zulu"),
        ("Copies", "TopAgain", "TopAgain"),
        ("Duplicate", "TopAgain", "Top TopAgain"),
        ("CommonRoot", "TopAgain", "TopAgain TopEmpty"),
        ("Unchanged", "Top", "Top"),
        ("SkipEmpty", "Top", "Alpha TopEmpty"),
        ("SkipIndirect", "Top", "Alpha Top"),
        ("DeepSkip", "Top", "Alpha TopEmpty"),
        ("Mixed", "Zulu", "Alpha Zulu"),
        ("Redeclared", "Defaulted", ""),
        ("UsesDefault", "Defaulted", "Defaulted"),
    ] {
        let doc = query(&engine, "Cases", CASES, owner, "run(").await?;
        assert!(
            doc.contains(&format!("(psi_element://check.{from})\n")),
            "{owner}: {doc}"
        );
        let section = doc.split_once("\n | \n").unwrap().1;
        assert!(
            section.starts_with(&format!("[`{from}`](psi_element://check.{from})\n")),
            "{owner}: {doc}"
        );
        assert_eq!(
            method_links(&doc),
            methods
                .split_whitespace()
                .map(|m| format!("check.{m}#run(java.lang.String)"))
                .collect::<Vec<_>>(),
            "{owner}: {doc}"
        );
        if owner == "UsesDefault" {
            assert!(doc.contains("\nOverrides:\n"), "{doc}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn inherit_doc_resumes_at_the_provider_of_each_section() -> Result<()> {
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Cases.java"), CASES)?;
    for (owner, body, argument, returns) in [
        (
            "Embedded",
            "Derives Top.",
            "middle (top name )",
            "top result plus",
        ),
        (
            "InlineChild",
            "Extra: Derives Top.",
            "includes middle (top name )",
            "now top result plus",
        ),
        ("Copies", "Again.", "top name", "again result"),
        ("Plain", "Top.", "new x", "top result"),
        ("Declares", "Local only.", "top name", "top result"),
        (
            "FromParent",
            "local Parent.",
            "parent name",
            "parent result",
        ),
    ] {
        let doc = query(&engine, "Cases", CASES, owner, "run(").await?;
        assert!(
            doc.contains(&format!("\n{body}\n"))
                && doc.contains(&format!(" – {argument} |"))
                && doc.ends_with(&format!("\n{returns}\n |")),
            "{owner}: {doc}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn only_explicit_inherit_doc_in_a_throws_tag_copies_the_description() -> Result<()> {
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Extra.java"), EXTRA)?;
    for (owner, exception) in [
        ("PlainErrors", ""),
        ("SomeErrors", "IOException"),
        ("SubErrors", "FileNotFoundException"),
        ("ExplicitErrors", "IOException"),
    ] {
        let doc = query(&engine, "Extra", EXTRA, owner, "load(").await?;
        assert_eq!(
            doc.contains("Throws:\n"),
            !exception.is_empty(),
            "{owner}: {doc}"
        );
        if !exception.is_empty() {
            assert!(
                doc.contains(&format!("(psi_element://java.io.{exception})")),
                "{owner}: {doc}"
            );
        }
        assert_eq!(
            doc.contains("see bad I/O"),
            owner == "ExplicitErrors",
            "{owner}: {doc}"
        );
        assert_eq!(
            doc.contains("bad key."),
            owner == "ExplicitErrors",
            "{owner}: {doc}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn sdk_super_documentation_follows_the_matching_overload_and_not_just_arity() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/LibraryChild.java"), LIBRARY)?;
    for (owner, method, targets) in [
        (
            "FromList",
            "remove(Object",
            "java.util.ArrayList#remove(java.lang.Object)",
        ),
        ("FromList", "remove(int", "java.util.ArrayList#remove(int)"),
        ("FromList", "get(String", ""),
        ("FromList", "get(int", "java.util.ArrayList#get(int)"),
        (
            "FromList",
            "add(String",
            "java.util.AbstractList#add(java.lang.Object) java.util.ArrayList#add(java.lang.Object)",
        ),
        (
            "FromAbstract",
            "get(int",
            "java.util.AbstractList#get(int) java.util.List#get(int)",
        ),
        (
            "FromAbstract",
            "remove(int",
            "java.util.List#remove(int) java.util.AbstractList#remove(int)",
        ),
        ("WaitImpl", "get()", "check.Waiting#get()"),
        ("HasEquals", "equals(", ""),
        (
            "HasEquality",
            "equals(",
            "check.HasEquals#equals(java.lang.Object) java.lang.Object#equals(java.lang.Object)",
        ),
    ] {
        let doc = query(&engine, "LibraryChild", LIBRARY, owner, method).await?;
        assert_eq!(
            method_links(&doc),
            targets.split_whitespace().collect::<Vec<_>>(),
            "{owner}.{method}: {doc}"
        );
        if method == "get(String" {
            assert!(!doc.contains("From class"), "{doc}");
        }
        if method == "remove(Object" {
            assert!(
                doc.contains("first occurrence") && doc.contains("`item` – element"),
                "{doc}"
            );
        }
        if owner == "WaitImpl" {
            assert!(
                doc.contains("From interface:\n | \n[`Future`]")
                    && doc.contains("the computed result"),
                "{doc}"
            );
        }
        if owner == "HasEquals" {
            assert!(doc.contains("From class:\n | \n[`Object`]"), "{doc}");
        }
    }
    Ok(())
}

const SELECT: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/Select.java");

#[tokio::test]
async fn generic_hierarchies_compare_the_declared_key_and_the_substituted_signature() -> Result<()>
{
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Select.java"), SELECT)?;
    for (owner, methods) in [
        ("Base", "ParentB"),
        ("Middle", "ParentB Base"),
        ("First", "ParentB Base"),
        ("Second", "Base Middle"),
        ("Third", "Middle"),
        ("Fourth", "Middle"),
        ("Fifth", "Middle"),
        ("Sixth", "Second"),
        ("Direct", "ParentA ParentB"),
        ("Both", "ParentA ParentB"),
    ] {
        let doc = query(&engine, "Select", SELECT, owner, "put(").await?;
        assert_eq!(
            method_links(&doc),
            methods
                .split_whitespace()
                .map(|m| format!(
                    "check.{m}#put(java.lang.{})",
                    if m == "Second" { "String" } else { "Object" }
                ))
                .collect::<Vec<_>>(),
            "{owner}: {doc}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn inheritance_keeps_empty_tags_and_the_source_scope_of_a_copied_description() -> Result<()> {
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Select.java"), SELECT)?;
    for (owner, method, fragment) in [
        ("Selected", "read(", "Chosen Fourth. .\n"),
        ("Missing", "read(", "Chosen .\n"),
        (
            "Triple",
            "read(",
            "From interface:\n | \n[`Three`](psi_element://check.Three)\nOne.",
        ),
        (
            "FQN",
            "accept(",
            "[`java.util.function.IntConsumer`](psi_element://java.util.function.IntConsumer)\nPerforms",
        ),
        (
            "Renamed",
            "id(",
            "`newName` – data |\n| \nType parameters:\n | `<U>` – Type. |\n| \nReturns:\n | \nresult",
        ),
        (
            "Hollow",
            "id(",
            "`newName` |\n| \nType parameters:\n | `<U>` – Type. |\n| \nReturns:\n | \n |",
        ),
    ] {
        let doc = query(&engine, "Select", SELECT, owner, method).await?;
        assert!(doc.contains(fragment), "{owner}: {doc}");
    }
    Ok(())
}

#[tokio::test]
async fn a_paragraph_inside_a_cell_closes_the_provider_paragraph() -> Result<()> {
    let (root, engine) = setup()?;
    const FLOW: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/Flow.java");
    fs::write(root.path().join("src/check/Flow.java"), FLOW)?;
    for (method, fragment) in [
        ("one(", "\ntext\nafter. |"),
        ("two(", "\nbefore\ntext\nafter. |"),
        ("three(", "\nany\nthing\n |"),
        ("four(", "\n- one\n\nafter. |"),
        ("five(", "\ninside\nafter |"),
        (
            "six(",
            "`value` –\nHere\nOK |\n| --- | --- |\n| \nReturns:\n | \ntext\nmore\n |\n| \nSince:\n | \nText\nLine 2\n |",
        ),
        ("seven(", "\nplain\n |"),
    ] {
        let doc = query(&engine, "Flow", FLOW, "Flow", method).await?;
        assert!(doc.contains(fragment), "{method}: {doc}");
    }
    Ok(())
}

#[tokio::test]
async fn flattened_supers_follow_the_first_merged_signature_and_covariant_returns() -> Result<()> {
    let (root, engine) = setup()?;
    const ORDER: &str =
        include_str!("../../../../../tests/fixtures/navigation/javadoc/Ordering.java");
    fs::write(root.path().join("src/check/Ordering.java"), ORDER)?;
    for (owner, methods) in [
        ("CheckJoining", "Earlier Later"),
        ("CheckNarrowing", "Specific"),
        ("CheckFirstTwo", "Earlier Later"),
        ("CheckSwap", "Later"),
        ("CheckNarrow", "Specific"),
        ("CheckTripleRoot", "Earlier Later Peer"),
        ("CheckTripleMiddle", "Earlier Later Peer"),
        ("CheckTripleEnd", "Later Peer"),
        ("CheckDefaults", "Supplied"),
        ("Supplied", "Earlier"),
    ] {
        let doc = query(&engine, "Ordering", ORDER, owner, "read(").await?;
        assert_eq!(
            method_links(&doc),
            methods
                .split_whitespace()
                .map(|m| format!("check.{m}#read()"))
                .collect::<Vec<_>>(),
            "{owner}: {doc}"
        );
    }
    Ok(())
}
