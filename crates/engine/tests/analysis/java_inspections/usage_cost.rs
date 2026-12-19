//! Public checks of the scope and file limits of Java unused symbol searches.
use super::{Engine, Result, Value, findings, fs, json, workspace};
use std::sync::Arc;

async fn unused(engine: &Arc<Engine>) -> Result<Vec<String>> {
    let from_file = engine
        .call(
            "get_file_problems",
            json!({
                "filePath":"src/tester/Entry.java","errorsOnly":false
            }),
            Default::default(),
        )
        .await?;
    let methods = |rows: &[Value]| {
        rows.iter()
            .filter_map(|row| {
                let desc = row["description"].as_str()?;
                Some(
                    desc.strip_prefix("Method '")?
                        .strip_suffix("()' is never used")?
                        .to_owned(),
                )
            })
            .collect::<Vec<_>>()
    };
    let names = methods(from_file["errors"].as_array().unwrap());
    assert_eq!(names, methods(&findings(engine, "Entry", "warning").await?));
    Ok(names)
}

#[tokio::test]
async fn word_search_counts_distinct_files_including_resources_and_rechecks_edits() -> Result<()> {
    let (root, engine) = workspace(&[
        (
            "Entry.java",
            r#"package tester;
public class Entry {
    public void repeated() {}
    public void embedded() {}
    public void inText() {}
    public void inXml() {}
}"#,
        ),
        (
            "Client.java",
            "package tester; class Client { Entry entry; }",
        ),
    ])?;
    let dir = root.path().join("src/tester");
    for i in 0..11 {
        fs::write(
            dir.join(format!("Other{i}.java")),
            "package tester; // repeated repeated embeddedX preembedded\n",
        )?;
        fs::write(dir.join(format!("note{i}.txt")), "inText inText")?;
        fs::write(dir.join(format!("data{i}.xml")), "<item id=\"inXml\"/>")?;
    }
    assert_eq!(unused(&engine).await?, ["embedded"]);
    for i in 0..2 {
        fs::write(
            dir.join(format!("Other{i}.java")),
            "package tester; // replaced replaced embeddedX preembedded\n",
        )?;
        fs::write(dir.join(format!("note{i}.txt")), "inTest inTest")?;
        fs::remove_file(dir.join(format!("data{i}.xml")))?;
    }
    assert_eq!(
        unused(&engine).await?,
        ["repeated", "embedded", "inText", "inXml"]
    );
    fs::write(dir.join("extra.txt"), "inText inXml repeated")?;
    fs::write(dir.join("more.txt"), "inText inXml repeated")?;
    assert_eq!(unused(&engine).await?, ["embedded"]);
    fs::write(root.path().join(".gitignore"), "*.txt\n")?;
    assert_eq!(
        unused(&engine).await?,
        ["repeated", "embedded", "inText", "inXml"]
    );
    Ok(())
}

#[tokio::test]
async fn word_search_stops_at_ten_other_files_or_half_a_mib() -> Result<()> {
    let (root, engine) = workspace(&[
        (
            "Entry.java",
            r#"package tester;
public class Entry {
    public void nineFiles() {}
    public void tenFiles() {}
    public void belowBytes() {}
    public void atBytes() {}
}"#,
        ),
        (
            "Client.java",
            "package tester; class Client { Entry entry; }",
        ),
    ])?;
    let dir = root.path().join("src/tester");
    for n in 0..10 {
        let words = if n == 9 {
            "tenFiles"
        } else {
            "nineFiles tenFiles"
        };
        fs::write(
            dir.join(format!("Use{n}.java")),
            format!("package tester; // {words}\n"),
        )?;
    }
    for (word, size) in [("belowBytes", 524287), ("atBytes", 524288)] {
        for i in 0..4 {
            let mut content = format!("package tester; // {word}\n/*").into_bytes();
            let bytes = if i < 3 { 131072 } else { size - 3 * 131072 };
            content.resize(bytes - 2, b' ');
            content.extend_from_slice(b"*/");
            fs::write(dir.join(format!("Size{word}{i}.java")), content)?;
        }
    }
    assert_eq!(unused(&engine).await?, ["nineFiles", "belowBytes"]);
    Ok(())
}

#[tokio::test]
async fn search_cost_uses_java_tokens_and_the_ide_word_keys() -> Result<()> {
    let short = "b".repeat(100);
    let long = "c".repeat(101);
    let entry = format!(
        r#"package tester;
public class Entry {{
    public void price$usd() {{}}
    public void usd() {{}}
    public void child() {{}}
    public void word() {{}}
    public void token() {{}}
    public void exact$mark() {{}}
    public void lowercase() {{}}
    public void mixedCase() {{}}
    public void FB() {{}}
    public void Aa() {{}}
    public void escaped() {{}}
    public void {short}() {{}}
    public void {long}() {{}}
}}"#
    );
    let (root, engine) = workspace(&[
        ("Entry.java", &entry),
        ("Client.java", "package tester; class Client { Entry e; }"),
    ])?;
    for n in 0..11 {
        let source = format!(
            r#"package tester;
class Other{n} {{
    String price$usd, pref$child;
    String data = "LowerCase mixedcase éword \nescaped";
    // before$token$after exact$mark Ea BB
    // {short} {long}
}}"#
        );
        fs::write(
            root.path().join(format!("src/tester/Other{n}.java")),
            source,
        )?;
    }
    // Ea and BB share the UTF-16 hashes of FB and Aa respectively.
    // Comments split at '$'. Java identifiers retain it.
    assert_eq!(
        unused(&engine).await?,
        ["usd", "child", "word", "exact$mark", "mixedCase", &long]
    );
    Ok(())
}
