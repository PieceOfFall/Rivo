use super::{Result, Value, at, findings, findings_at_level, fs, workspace};
const SAMPLES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/inspections/javadoc/Samples.java"
));
const DOCUMENTATION: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/inspections/javadoc/Documentation.java"
));
const UNAVAILABLE: &str = "'@snippet' tag is not available at this language level";

fn named(rows: &[Value], message: &str) -> Vec<(u64, u64)> {
    let selected: Vec<Value> = rows
        .iter()
        .filter(|row| row["description"] == message)
        .cloned()
        .collect();
    at(&selected, "JavadocDeclaration")
}

#[tokio::test]
async fn description_elements_are_distinct_from_inline_data_and_block_tags() -> Result<()> {
    for level in ["JDK_1_8", "JDK_17", "JDK_18", "JDK_21"] {
        let rows = findings_at_level("Documentation", DOCUMENTATION, level).await?;
        let before_18 = matches!(level, "JDK_1_8" | "JDK_17");
        let expected = if before_18 {
            vec![(3, 5), (15, 17), (23, 18)]
        } else {
            Vec::new()
        };
        assert_eq!(named(&rows, UNAVAILABLE), expected, "{level}");
        assert_eq!(named(&rows, "Wrong tag 'snippets'"), [(23, 33)]);
        assert_eq!(
            named(&rows, "Tag 'snippet' is not allowed here").len(),
            usize::from(before_18)
        );
        assert_eq!(
            named(&rows, "Tag 'hidden' is not allowed here").len(),
            usize::from(level == "JDK_1_8")
        );
        assert_eq!(at(&rows, "JavadocReference"), [(15, 31)]);
        assert_eq!(
            at(&rows, "JavadocDeclaration").len(),
            expected.len() + 2 + usize::from(before_18) + usize::from(level == "JDK_1_8"),
            "{rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn snippet_references_use_the_source_directory_and_owner_suppression() -> Result<()> {
    let (root, e) = workspace(&[("Samples.java", SAMPLES)])?;
    let dir = root.path().join("src/tester/snippet-files");
    for name in ["Found.java", "subdir/Child.txt", "demo/Code.java"] {
        let file = dir.join(name);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, "// example")?;
    }
    let rows = findings(&e, "Samples", "warning").await?;
    assert_eq!(
        named(&rows, UNAVAILABLE),
        [
            (3, 7),
            (3, 34),
            (6, 10),
            (7, 16),
            (9, 5),
            (22, 9),
            (23, 9),
            (24, 9),
            (25, 9),
            (26, 9),
            (27, 9),
            (28, 9),
            (29, 9),
            (43, 10),
            (51, 10)
        ]
    );
    assert_eq!(named(&rows, "Wrong tag 'custom'"), [(16, 64)]);
    assert_eq!(named(&rows, "Wrong tag 'weirdTag'"), [(18, 4)]);
    assert_eq!(named(&rows, "Wrong tag 'Snippet'"), [(47, 10)]);
    assert_eq!(at(&rows, "DanglingJavadoc"), [(55, 5), (58, 5)]);
    assert!(at(&rows, "JavadocBlankLines").is_empty());
    assert_eq!(
        at(&rows, "JavadocReference"),
        [
            (23, 23),
            (24, 23),
            (27, 24),
            (28, 24),
            (29, 23),
            (36, 30),
            (41, 24)
        ]
    );
    for (line, path) in [
        (23, "Other"),
        (24, "More.txt"),
        (27, "demo/More.java"),
        (28, "String.java"),
        (29, "subdir/Missing.java"),
        (36, "Example.java"),
        (41, "Missing.java"),
    ] {
        let expected = format!("Snippet file 'snippet-files/{path}' is not found");
        assert!(
            rows.iter().any(|d| d["line"] == line
                && d["description"] == expected
                && d["severity"] == "ERROR"),
            "{expected}"
        );
    }
    fs::write(dir.join("Missing.java"), "// new example")?;
    let updated = findings(&e, "Samples", "error").await?;
    assert_eq!(
        at(&updated, "JavadocReference"),
        [(23, 23), (24, 23), (27, 24), (28, 24), (29, 23), (36, 30)]
    );
    Ok(())
}

#[tokio::test]
async fn project_tags_are_exact_and_do_not_enable_a_language_feature() -> Result<()> {
    let (root, e) = workspace(&[(
        "Names.java",
        r#"package tester;
/**
 * {@snippet : int x = 1;}
 * {@custom value}
 * {@inline text}
 * @weirdTag v
 * @exampleTag v
 * @weirdTag2 v
 * @custom time
 */
public class Names {}"#,
    )])?;
    let dir = root.path().join(".idea/inspectionProfiles");
    fs::create_dir_all(&dir)?;
    fs::write(
        dir.join("Project_Default.xml"),
        r#"<profile><inspection_tool class="JavadocDeclaration" enabled="true" level="WARNING">
        <option name="ADDITIONAL_TAGS" value="weirdTag, exampleTag custom" />
        </inspection_tool></profile>"#,
    )?;
    let rows = findings(&e, "Names", "warning").await?;
    assert_eq!(named(&rows, UNAVAILABLE), [(3, 5)]);
    assert_eq!(named(&rows, "Wrong tag 'inline'"), [(5, 5)]);
    assert_eq!(named(&rows, "Wrong tag 'weirdTag2'"), [(8, 4)]);
    assert_eq!(at(&rows, "JavadocDeclaration").len(), 3, "{rows:?}");
    Ok(())
}

#[tokio::test]
async fn block_tags_follow_the_owning_declaration_and_ignore_literal_data() -> Result<()> {
    let code = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/javadoc/Kinds.java"
    ));
    let rows = findings_at_level("Kinds", code, "JDK_17").await?;
    assert_eq!(
        named(&rows, "Tag 'provides' is not allowed here"),
        [(10, 4)]
    );
    assert_eq!(named(&rows, "Tag 'uses' is not allowed here"), [(9, 4)]);
    assert_eq!(named(&rows, "Wrong tag 'a$bc'"), [(40, 9)]);
    assert_eq!(
        at(&rows, "JavadocDeclaration"),
        [
            (4, 4),
            (5, 4),
            (7, 4),
            (8, 4),
            (9, 4),
            (10, 4),
            (15, 8),
            (16, 8),
            (17, 8),
            (18, 8),
            (19, 8),
            (21, 8),
            (27, 8),
            (28, 8),
            (29, 8),
            (31, 8),
            (40, 9),
            (41, 8),
            (44, 8),
            (45, 8)
        ],
        "{rows:?}"
    );
    assert!(at(&rows, "JavadocReference").is_empty());
    Ok(())
}
