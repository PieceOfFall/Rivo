//! Strict Java quick documentation, checked at both sides of each binding.
mod sdk;

use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

const API: &str = r#"package library;

/** Renders a label. */
public interface Labeler {
    /** Label the text.
     * @param text user input
     * @return the label
     */
    String label(String text);
}
"#;

const LABEL: &str = r#"package library;

public class Label implements Labeler {
    private static final String PREFIX = "ID: ";
    /** Format a label. */
    @Override
    public String label(String word) {
        return PREFIX + normalize(word);
    }
    private String normalize(String s) {
        return s.trim().toUpperCase(java.util.Locale.ROOT);
    }
    public static void main(String[] args) {
        Label item = new Label();
        System.out.println(item.label("one"));
    }
    private String maybe(String value) {
        return value == null ? null : value.trim();
    }
}
"#;

fn project() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    fs::create_dir(root.path().join(".idea"))?;
    fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_1_8" project-jdk-name="temurin8" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    fs::write(root.path().join("Label.java"), LABEL)?;
    fs::write(root.path().join("Labeler.java"), API)?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    Ok((root, engine))
}
async fn at(engine: &Arc<Engine>, line: usize, token: &str) -> Result<Value> {
    let l = LABEL.lines().nth(line - 1).unwrap();
    let index = l.find(token).unwrap();
    let col = l[..index].encode_utf16().count() + 1;
    engine
        .call(
            "get_symbol_info",
            json!({"filePath":"Label.java","line":line,"column":col}),
            Default::default(),
        )
        .await
}

#[tokio::test]
async fn declaration_and_reference_share_inherited_parameter_and_return_docs() -> Result<()> {
    let (_root, e) = project()?;
    let declaration = at(&e, 7, "label").await?;
    let usage = at(&e, 15, "label").await?;
    assert!(declaration.get("symbolInfo").is_none(), "{declaration}");
    assert_eq!(usage["symbolInfo"]["declarationLine"], 7);
    assert_eq!(usage["documentation"], declaration["documentation"]);
    let markdown = usage["documentation"].as_str().unwrap();
    assert!(
        markdown.contains("Format a label.") && markdown.contains("Specified by:"),
        "{markdown}"
    );
    let expected = if rivo_toolchain::jdk::java_home().is_some() {
        "library.Labeler#label(java.lang.String)"
    } else {
        "library.Labeler#label(String)"
    };
    assert!(markdown.contains(expected), "{markdown}");
    assert!(
        markdown.contains("word")
            && markdown.contains("user input")
            && markdown.contains("the label"),
        "{markdown}"
    );
    let parameter = at(&e, 8, "word").await?;
    assert_eq!(parameter["symbolInfo"]["name"], "word");
    assert!(
        parameter["documentation"]
            .as_str()
            .unwrap()
            .ends_with("word\u{60} – user input"),
        "{parameter}"
    );
    Ok(())
}

#[tokio::test]
async fn quick_docs_show_type_links_modifiers_values_and_package_members() -> Result<()> {
    let (root, e) = project()?;
    let title = at(&e, 3, "Label").await?;
    let doc = title["documentation"].as_str().unwrap();
    assert!(
        doc.contains("public class Label\nimplements [")
            && doc.contains("psi_element://library.Labeler"),
        "{doc}"
    );
    let pkg = at(&e, 1, "library").await?;
    let text = pkg["documentation"].as_str().unwrap();
    assert!(
        text.contains("Package classes:")
            && text.contains("psi_element://library.Label")
            && text.contains("psi_element://library.Labeler"),
        "{text}"
    );
    let field = at(&e, 8, "PREFIX").await?;
    let doc = field["documentation"].as_str().unwrap();
    assert!(
        doc.contains("private static final ") && doc.ends_with("PREFIX = \"ID: \""),
        "{doc}"
    );
    let local = at(&e, 15, "item").await?;
    let doc = local["documentation"].as_str().unwrap();
    assert!(
        doc.contains("item = new ") && doc.matches("psi_element://library.Label").count() == 2,
        "{doc}"
    );
    if rivo_toolchain::jdk::java_home().is_some() {
        let main = at(&e, 13, "main").await?;
        let doc = main["documentation"].as_str().unwrap();
        assert!(
            doc.contains("public static\u{a0}void\u{a0}main(")
                && doc.contains("psi_element://java.lang.String)[]\u{a0}args"),
            "{doc}"
        );
    }
    let native = Engine::new(
        &[root.path().into()],
        Config {
            enhanced: true,
            ..Config::default()
        },
    )?;
    assert_eq!(
        at(&native, 3, "Label").await?["symbolInfo"]["name"],
        "Label"
    );
    Ok(())
}

#[tokio::test]
async fn inferred_nullness_requires_proven_return_and_parameter_contracts() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (_root, e) = project()?;
    let strict = at(&e, 10, "normalize").await?;
    assert_eq!(
        strict["documentation"]
            .as_str()
            .unwrap()
            .matches("_@NotNull_")
            .count(),
        2,
        "{strict}"
    );
    let optional = at(&e, 17, "maybe").await?;
    assert!(
        !optional["documentation"]
            .as_str()
            .unwrap()
            .contains("_@NotNull_"),
        "{optional}"
    );
    Ok(())
}

#[tokio::test]
async fn package_hits_are_confined_to_the_name_after_the_keyword() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("A.java"), "package a;\nclass A {}")?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let at = |column| {
        engine.call(
            "get_symbol_info",
            json!({"filePath":"A.java","line":1,"column":column}),
            Default::default(),
        )
    };
    assert_eq!(at(2).await?, json!({"documentation":""}));
    assert!(
        at(9).await?["documentation"]
            .as_str()
            .unwrap()
            .contains("psi_element://a.A")
    );
    Ok(())
}
