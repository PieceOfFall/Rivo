//! SnippetMarkup and the Java PSI provider use different renderers.
use super::{Engine, Result, fs, json, markup::setup};
use std::sync::Arc;

const SOURCE: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/DocSnips.java");

async fn body(engine: &Arc<Engine>, method: &str) -> Result<String> {
    content(engine, SOURCE, method).await
}

async fn content(engine: &Arc<Engine>, source: &str, method: &str) -> Result<String> {
    let (line, text) = source
        .lines()
        .enumerate()
        .find(|(_, s)| s.contains(&format!("void show{method}(")))
        .unwrap();
    let response = engine
        .call(
            "get_symbol_info",
            json!({
                "filePath":"src/check/DocSnips.java","line":line+1,"column":text.find('(').unwrap()
            }),
            Default::default(),
        )
        .await?;
    let doc = response["documentation"].as_str().unwrap();
    Ok(doc
        .split_once("Begin")
        .unwrap()
        .1
        .strip_suffix("end.")
        .unwrap()
        .to_owned())
}
fn fence(text: &str) -> String {
    format!("\n```\n{text}\n```\n")
}

#[tokio::test]
async fn snippet_links_use_resolved_external_members_and_exact_overloads() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/DocSnips.java"), SOURCE)?;
    for (method, targets) in [
        ("Inline", ""),
        ("Unknown", ""),
        ("Java", "java.lang.String"),
        ("Local", ""),
        (
            "Use",
            "java.lang.String java.lang.System java.lang.System#out java.io.PrintStream#println(java.lang.String)",
        ),
        (
            "Math",
            "java.lang.Math java.lang.Math#abs(int) java.lang.Integer java.lang.Integer#parseInt(java.lang.String)",
        ),
        (
            "Types",
            "java.util.ArrayList java.lang.String java.util.ArrayList java.util.ArrayList#add(java.lang.Object)",
        ),
        (
            "Import",
            "java.util.List java.lang.String java.util.List java.util.List#of(java.lang.Object)",
        ),
        (
            "WithImport",
            "java.util.List java.util.List java.lang.String java.util.List java.util.List#of(java.lang.Object)",
        ),
        (
            "Host",
            "check.DocSnips#own(int) check.DocSnips check.DocSnips#own(int) check.DocSnips check.DocSnips#own(int)",
        ),
        (
            "New",
            "java.lang.Object java.lang.Object java.lang.Object#toString()",
        ),
        (
            "Reference",
            "java.lang.Runnable java.lang.System java.lang.System#out java.io.PrintStream#println()",
        ),
    ] {
        let value = body(&engine, method).await?;
        let hrefs = value
            .split("](psi_element://")
            .skip(1)
            .map(|part| {
                let target = part.split_once(')').unwrap().0;
                if target.contains('(') {
                    format!("{target})")
                } else {
                    target.to_owned()
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(
            hrefs,
            targets.split_whitespace().collect::<Vec<_>>(),
            "{method}: {value}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn snippet_markup_controls_regions_replacements_whitespace_and_links() -> Result<()> {
    let (root, engine) = setup()?;
    // The blank line in the original fixture has one space after the star.
    let raw = SOURCE.replace("\n     *\n", "\n     * \n");
    fs::write(root.path().join("src/check/DocSnips.java"), raw)?;
    for (method, expected) in [
        ("Inline", " int count = 2; count++;"),
        ("Js", " alert(\"foo\");"),
        ("Plain", " hello **word** & x;"),
        ("Unknown", " System.out.println(\"hi\");"),
        (
            "Multiline",
            "      int a = 1;\n        int b = 2;\n\n      int c = a+b;",
        ),
        ("Highlight", "int x = 1; \n int y = 2;"),
        ("Replace", "int secret = ...; \n int later = 42;"),
        (
            "Link",
            "[\n```\nThing\n```\n](psi_element://java.lang.String) foo; ",
        ),
        ("Region", "  int body = 42;\n  "),
        ("MissingRegion", "Region not found: x"),
        ("Strings", "String s = \"hi\";\nSystem.out.println(s);"),
    ] {
        assert_eq!(body(&engine, method).await?, fence(expected), "{method}");
    }
    assert_eq!(body(&engine, "Empty").await?, " {@snippet } ");
    Ok(())
}

#[tokio::test]
async fn external_snippet_files_use_the_hosts_snippet_directory() -> Result<()> {
    let (root, engine) = setup()?;
    let base = root.path().join("src/check/snippet-files");
    fs::create_dir(&base)?;
    fs::write(root.path().join("src/check/DocSnips.java"), SOURCE)?;
    fs::write(
        base.join("Example.java"),
        include_str!("../../../../../tests/fixtures/navigation/javadoc/Example.java"),
    )?;
    fs::write(base.join("test.txt"), "  Here.\n    Next.\n")?;
    assert_eq!(
        body(&engine, "Missing").await?,
        " Snippet not found: doesnotexist.txt "
    );
    assert_eq!(body(&engine, "Txt").await?, fence("  Here.\n    Next."));
    if rivo_toolchain::jdk::java_home().is_some() {
        let field = "    [\n```\nString\n```\n](psi_element://java.lang.String) field = \"Hello\";";
        assert_eq!(
            body(&engine, "Part").await?,
            fence(&format!("{field}\n    "))
        );
        assert_eq!(
            body(&engine, "File").await?,
            fence(&format!("class Example {{\n    \n{field}\n    }}"))
        );
    }
    Ok(())
}

#[tokio::test]
async fn directives_apply_to_the_current_line_next_line_or_named_region() -> Result<()> {
    let (root, engine) = setup()?;
    const STYLES: &str =
        include_str!("../../../../../tests/fixtures/navigation/javadoc/SnippetStyles.java");
    fs::write(root.path().join("src/check/DocSnips.java"), STYLES)?;
    fs::write(root.path().join("src/check/Secret.txt"), "outside snippets")?;
    for (case, expected) in [
        ("Region", "int a=1;\nint b=2;"),
        ("RegionFirst", "int a=1;"),
        ("RegionLine", "int a = 3; int b = 4; "),
        ("RegionOther", "int b = 4; "),
        ("Multi", "String s = \"yes\"; \nString t = \"ok\";"),
        ("Next", "int a = number;\nint b = 22;"),
        ("Regex", "int x = 27L; "),
        ("All", "... int b=2;"),
        (
            "LinkMethod",
            "[\n```\ncall\n```\n](psi_element://java.lang.Math#abs(int))(1); ",
        ),
        ("LinkBad", "[\n```\nT\n```\n](psi_element://Missing) name; "),
        ("LinkPlain", "int [label](psi_element://java.lang.String); "),
        ("Twice", "int key2 = 2; "),
        ("MarkRegion", "long a=1;\nlong b=2;\nint c=3;"),
        ("Text", "text **bold** & ok.\n    5 > 2"),
        ("NonJava", "abc\nmore"),
        ("Invalid", " a "),
        ("Incomplete", "Region not found: null"),
        ("Mixed", " int i=1;"),
    ] {
        assert_eq!(
            content(&engine, STYLES, case).await?,
            fence(expected),
            "{case}"
        );
    }
    assert_eq!(
        content(&engine, STYLES, "Path").await?,
        " Snippet not found: ../Secret.txt "
    );
    assert_eq!(
        content(&engine, STYLES, "MissingClass").await?,
        " Snippet not found: Missing "
    );
    Ok(())
}

#[tokio::test]
async fn bounded_patterns_in_a_single_snippet() -> Result<()> {
    let (root, engine) = setup()?;
    let mut source =
        String::from("package check; public class DocSnips {\n/** Begin {@snippet :\n");
    for number in 0..65 {
        source.push_str(&format!(
            " * int a{number} = 1; // @replace regex=\"a{number}\" replacement=\"val\"\n"
        ));
    }
    source.push_str(" * } end. */\npublic void showPatterns() {}\n}\n");
    fs::write(root.path().join("src/check/DocSnips.java"), &source)?;
    let error = content(&engine, &source, "Patterns").await.unwrap_err();
    assert!(
        error.to_string().contains("Too many snippet patterns"),
        "{error}"
    );
    Ok(())
}
