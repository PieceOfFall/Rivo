use super::{Result, at, findings, fs, workspace};

#[tokio::test]
async fn local_java_snippets_participate_only_in_a_global_reference_search() -> Result<()> {
    for (header, active) in [
        ("", true),
        ("lang=\"java\"", true),
        ("lang=\"JAVA\"", true),
        ("lang=\"text\"", false),
        ("lang=\"javascript\"", false),
    ] {
        let sample = format!(
            "package tester;
public class Example {{
    /** {{@snippet {header} :
     * Example.runSample(1);
     * }} */
    public static void runSample(int n) {{System.out.print(n);}}
    public static void runSample(String s) {{System.out.print(s);}}
}}"
        );
        let (root, engine) = workspace(&[
            ("Example.java", &sample),
            ("Words.java", "package tester; class Words {}"),
        ])?;
        let query = || findings(&engine, "Example", "warning");
        let both = vec![(2, 14), (6, 24), (7, 24)];
        assert_eq!(
            at(&query().await?, "unused"),
            both,
            "no external occurrences, {header}"
        );
        let path = root.path().join("src/tester/Words.java");
        fs::write(&path, "package tester; // runSample\nclass Words {}")?;
        let expected = if active {
            vec![(2, 14), (7, 24)]
        } else {
            both.clone()
        };
        assert_eq!(at(&query().await?, "unused"), expected, "{header}");
        fs::write(&path, "package tester; class Words {}")?;
        assert_eq!(
            at(&query().await?, "unused"),
            both,
            "removed external occurrence, {header}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn injected_code_resolves_calls_and_fields_without_searching_literals_or_other_owners()
-> Result<()> {
    let (_root, engine) = workspace(&[
        (
            "LocalQualified.java",
            include_str!(
                "../../../../../tests/fixtures/inspections/usage_search/LocalQualified.java"
            ),
        ),
        (
            "Words.java",
            "package tester; // qualified unqualified other without inLiteral inComment value\nclass Words {}",
        ),
        (
            "StandAlone.java",
            include_str!("../../../../../tests/fixtures/inspections/usage_search/StandAlone.java"),
        ),
        (
            "Client.java",
            include_str!("../../../../../tests/fixtures/inspections/usage_search/Client.java"),
        ),
    ])?;
    let rows = findings(&engine, "LocalQualified", "warning").await?;
    assert_eq!(
        at(&rows, "unused"),
        [(2, 14), (12, 17), (15, 24), (17, 24), (18, 24)],
        "{rows:?}"
    );
    let rows = findings(&engine, "StandAlone", "warning").await?;
    assert_eq!(
        at(&rows, "unused"),
        [(4, 24), (5, 24), (6, 24), (7, 24)],
        "{rows:?}"
    );
    Ok(())
}
