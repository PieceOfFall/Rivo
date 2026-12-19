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

#[tokio::test]
async fn shell_recovers_expressions_but_stops_before_an_unparseable_top_level_entry() -> Result<()>
{
    let (root, engine) = workspace(&[
        (
            "Samples.java",
            "package tester; public class Samples { public static void ping() {} }",
        ),
        ("Host.java", "package tester; class Host {}"),
    ])?;
    let host = root.path().join("src/tester/Host.java");
    for (example, active) in [
        ("Samples.ping(); ...;", true),
        ("...; Samples.ping();", false),
        ("int n; ...; Samples.ping();", false),
        ("missing(); Samples.ping();", true),
        ("int n = ; Samples.ping();", false),
        ("int n = 1\n Samples.ping();", false),
        ("Samples.ping()", true),
        ("Samples.ping(...);", true),
        ("String a = \"...\"; Samples.ping();", true),
        ("// ...\n Samples.ping();", true),
        (
            "class Inner { void run(int... args) { Samples.ping(); } }",
            true,
        ),
        ("class Inner { void run(...) { Samples.ping(); } }", false),
        (
            "class Inner { void run() { Samples.ping(); } void broken(...) {} }",
            false,
        ),
        ("class Inner { void run() { ...; Samples.ping(); } }", true),
        ("class Inner { void run() { Samples.ping(); ...; } }", true),
        ("class Inner { void first() { ... } } Samples.ping();", true),
    ] {
        fs::write(
            &host,
            format!(
                "package tester;\n/** {{@snippet :\n * {}\n * }} */\nclass Host {{}}",
                example.replace('\n', "\n * ")
            ),
        )?;
        let rows = findings(&engine, "Samples", "warning").await?;
        let unused = at(&rows, "unused");
        assert_eq!(unused.is_empty(), active, "{example} {rows:?}");
        if !active {
            assert_eq!(unused.len(), 2, "{example} {rows:?}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn shell_checks_class_headers_before_collecting_references_in_method_bodies() -> Result<()> {
    let (root, engine) = workspace(&[
        (
            "Resource.java",
            "package tester;\npublic abstract class Resource<T> {\n    protected Resource(int i) { System.out.print(i); }\n}",
        ),
        ("Client.java", "package tester; class Client {}"),
    ])?;
    for (params, valid) in [
        ("...", false),
        ("int... count", true),
        ("int x,", false),
        ("", true),
    ] {
        let src = format!(
            "package tester;
/** Example.
 * {{@snippet :
 * public class Wrapper {{
 *   private Wrapper({params}) {{ ... }}
 *   public static void run() {{
 *     new Resource<Wrapper>(2) {{}};
 *   }}
 * }}
 * }}
 */
public class Client {{}}"
        );
        fs::write(root.path().join("src/tester/Client.java"), src)?;
        let rows = findings(&engine, "Resource", "warning").await?;
        let positions = at(&rows, "unused");
        assert_eq!(positions.contains(&(2, 23)), !valid, "{params} {rows:?}");
        assert_eq!(positions.contains(&(3, 15)), !valid, "{params} {rows:?}");
    }
    Ok(())
}
