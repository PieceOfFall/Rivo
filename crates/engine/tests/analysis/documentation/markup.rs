//! Captured with the IDE's Java documentation provider and MCP converter.
use super::{Config, Engine, Result, fs, json};
use std::sync::Arc;

const SOURCE: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/Series.java");

pub(super) fn setup() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    fs::create_dir_all(root.path().join("src/check"))?;
    fs::create_dir(root.path().join(".idea"))?;
    fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17" project-jdk-name="temurin21" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    fs::write(root.path().join("src/check/Series.java"), SOURCE)?;
    fs::write(
        root.path().join("src/check/View.java"),
        include_str!("../../../../../tests/fixtures/navigation/javadoc/View.java"),
    )?;
    fs::write(root.path().join("src/check/Html.java"), HTML)?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    Ok((root, engine))
}

async fn at(engine: &Arc<Engine>, method: &str) -> Result<String> {
    let name = format!(" {method}(");
    let (row, col) = SOURCE
        .lines()
        .enumerate()
        .find_map(|(i, line)| {
            line.strip_prefix("    public abstract ")?;
            line.find(&name)
                .map(|offset| (i + 1, line[..=offset].encode_utf16().count() + 1))
        })
        .unwrap();
    let value = engine
        .call(
            "get_symbol_info",
            json!({
                "filePath":"src/check/Series.java", "line":row, "column":col
            }),
            Default::default(),
        )
        .await?;
    Ok(value["documentation"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn lists_track_nested_counters_and_do_not_reinterpret_escaped_markup() -> Result<()> {
    let (_root, engine) = setup()?;
    for (method, body) in [
        ("items", "Items:\n- One\n- Two\n\nEnd."),
        (
            "nested",
            "Items:\n- First `count`, yes.\n- Second **bold** value\n    1. Blue\n    2. Green\n\nTail.",
        ),
        ("start", "1. Bold\n2. Italic"),
        ("end", "One\n- Only"),
        ("literal", "For `<ul><li>one</li></ul>` and <li>."),
        ("para", "Hello\nsample\n- One\n- Two\n\nNext."),
        (
            "inner",
            "- outer\n    1. a\n    2. b\n\nrest\n- second\n\nEND",
        ),
    ] {
        let doc = at(&engine, method).await?;
        assert_eq!(doc.splitn(3, '\n').nth(2), Some(body), "{method}: {doc}");
    }
    let values = at(&engine, "values").await?;
    assert!(
        values.ends_with("\nvalues\n- a\n- b\n\n |\n| --- | --- |"),
        "{values}"
    );
    Ok(())
}

#[tokio::test]
async fn preformatted_blocks_retain_their_own_whitespace_and_code_fences() -> Result<()> {
    let (_root, engine) = setup()?;
    for (method, body) in [
        ("pre", "Code:x."),
        ("preSpace", "Code:xafter."),
        ("preLines", "Example.     a   = 1;\n     b   = 2;\n ."),
        ("preInline", "Beforehiafter."),
        ("fenced", "Hello\n```\na &lt; b\n```\n!"),
    ] {
        let doc = at(&engine, method).await?;
        assert_eq!(doc.splitn(3, '\n').nth(2), Some(body), "{method}: {doc}");
    }
    Ok(())
}

#[tokio::test]
async fn links_keep_labels_but_use_the_selected_declaration_in_the_target() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (_root, engine) = setup()?;
    let links = at(&engine, "links").await?;
    assert!(links.ends_with("See [`build`](psi_element://check.Series#build(java.lang.String...)), [`build(String[])`](psi_element://check.Series#build(java.lang.String...)), [`IntStream.of(int[])`](psi_element://java.util.stream.IntStream#of(int...))."),"{links}");
    let overloaded = at(&engine, "overload").await?;
    assert!(overloaded.ends_with("[`seek`](psi_element://check.Series#seek(java.lang.String)), [`seek(String)`](psi_element://check.Series#seek(java.lang.String)), [`seek(long)`](psi_element://check.Series#seek(long))."),"{overloaded}");
    let qualified = at(&engine, "keys").await?;
    assert!(qualified.ends_with("Type [`List`](psi_element://java.util.List) and [`java.util.Set`](psi_element://java.util.Set)."),"{qualified}");
    assert!(qualified.contains("\njava.util.Set\n"), "{qualified}");
    assert!(qualified.contains("\nList\n"), "{qualified}");
    Ok(())
}

async fn view(engine: &Arc<Engine>, name: &str) -> Result<String> {
    const TEXT: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/View.java");
    named(engine, "View", TEXT, name).await
}

const HTML: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/Html.java");

async fn named(engine: &Arc<Engine>, file: &str, source: &str, name: &str) -> Result<String> {
    let (i, line) = source
        .lines()
        .enumerate()
        .find(|(_, line)| {
            line.trim_start()
                .starts_with(&format!("public void {name}("))
        })
        .unwrap();
    let value = engine
        .call(
            "get_symbol_info",
            json!({"filePath":format!("src/check/{file}.java"),"line":i+1,"column":line.find('(').unwrap()}),
            Default::default(),
        )
        .await?;
    Ok(value["documentation"]
        .as_str()
        .unwrap()
        .splitn(3, '\n')
        .nth(2)
        .unwrap_or_default()
        .to_owned())
}

#[tokio::test]
async fn doc_labels_resolve_overloads_in_their_context_and_leave_misses_unlinked() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (_root, engine) = setup()?;
    for (name, body) in [
        (
            "showInner",
            "[`ping`](psi_element://check.View#ping(java.lang.Object)) [`ping(String)`](psi_element://check.View#ping(java.lang.String)) [`View`](psi_element://check.View) [`View.Nested`](psi_element://check.View.Nested) [`showInner()`](psi_element://check.View.Nested#showInner())",
        ),
        (
            "showInherited",
            "[`accept`](psi_element://check.Generic#accept(java.lang.Object)) accept(String) [`accept(Object)`](psi_element://check.Generic#accept(java.lang.Object))",
        ),
        (
            "showParams",
            "[`ping(String)`](psi_element://check.View#ping(java.lang.String)) ping(java.lang.Long) [`ping(String key)`](psi_element://check.View#ping(java.lang.String)) [`ping`](psi_element://check.View#ping(java.lang.Object)) [`ping(Object)`](psi_element://check.View#ping(java.lang.Object))",
        ),
        (
            "showLabels",
            "[`name label`](psi_element://check.View#ping(java.lang.String)) [ping(String)](psi_element://check.View#ping(java.lang.String)) value title",
        ),
    ] {
        assert_eq!(view(&engine, name).await?, body, "{name}");
    }
    Ok(())
}

#[tokio::test]
async fn erasure_rebuilds_generic_varargs_arrays_but_preserves_concrete_ellipsis() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (_root, engine) = setup()?;
    for (name, body) in [
        (
            "showJdk",
            "[`IntStream.of`](psi_element://java.util.stream.IntStream#of(int)) [`IntStream.of(int...)`](psi_element://java.util.stream.IntStream#of(int...)) [`IntStream.of(int[])`](psi_element://java.util.stream.IntStream#of(int...)) [`IntStream.of(int)`](psi_element://java.util.stream.IntStream#of(int)) IntStream.of(boolean)",
        ),
        (
            "showShort",
            "[`List`](psi_element://java.util.List) [`Map.Entry`](psi_element://java.util.Map.Entry) [`java.util.Set`](psi_element://java.util.Set) [`java.util.Arrays.asList`](psi_element://java.util.Arrays#asList(java.lang.Object[])) [`Math.PI`](psi_element://java.lang.Math#PI)",
        ),
        (
            "showMany",
            "[`List.of`](psi_element://java.util.List#of()) [`List.of(Object[])`](psi_element://java.util.List#of(java.lang.Object[])) [`List.of(Object...)`](psi_element://java.util.List#of(java.lang.Object[])) [`Map.put(Object, Object)`](psi_element://java.util.Map#put(java.lang.Object, java.lang.Object))",
        ),
    ] {
        assert_eq!(view(&engine, name).await?, body, "{name}");
    }
    Ok(())
}

#[tokio::test]
async fn html_text_and_inline_java_have_distinct_escaping_and_space_rules() -> Result<()> {
    let (_root, engine) = setup()?;
    for (method, expected) in [
        ("showSpaces", "one two **and B **_abc _now"),
        ("showBreaks", "Before\nafter\n\nlast"),
        ("showParagraph", "before\na\nb\nc\nparagraph\nafter"),
        (
            "showEmphasis",
            "**Bold**,_em_ and **strong**, ~~S~~, ~~strike~~, T, D.",
        ),
        ("showLiteral", "A `x y `B `a {x} c` Z &lt;"),
        (
            "showEscaped",
            "This `a + b` test `&lt;li&gt;` and &lt;x&gt; <code>.",
        ),
        (
            "showEntities",
            "Math: a < b & c > d, List<X> and &lt; A A 😀 © \" &apos; … –.",
        ),
        (
            "showHref",
            "A [simple **link**](https://example.test/a?x=1&b=2) and [title]().",
        ),
        (
            "showUnknown",
            "Hello@foo abcafter `line.separator` word important late.",
        ),
    ] {
        assert_eq!(
            named(&engine, "Html", HTML, method).await?,
            expected,
            "{method}"
        );
    }
    assert_eq!(
        view(&engine, "showCode").await?,
        "test <b>XX</b> `a < b && <em>abc</em>` <ok>."
    );
    Ok(())
}

#[tokio::test]
async fn block_markup_tracks_list_table_and_quote_context_across_omitted_closing_tags() -> Result<()>
{
    let (_root, engine) = setup()?;
    for (method, expected) in [
        ("showPreAttr", "A  a  b\nc."),
        ("showPreRun", "X   a    <   b\n   c+ 1"),
        ("showIndented", "Before\n```\nint x;\nint y;\n```\nafter"),
        ("showNested", "- a\n    - a1\n    - a2\n\n- b\n\nlast"),
        ("showItems", "1. A\nEnds\n2. B\nC"),
        (
            "showBlocks",
            "Text### Details\nafter\n> first\n> second\n\nend.",
        ),
        ("showImage", "Text ![icon](some.png), x, A, foo."),
        (
            "showTable",
            "Table\n\n| 1 | 2 |\n| --- | --- |\n| a | b |\nfinal.",
        ),
    ] {
        assert_eq!(
            named(&engine, "Html", HTML, method).await?,
            expected,
            "{method}"
        );
    }
    assert_eq!(
        view(&engine, "showLists").await?,
        "x\n- onetwo\nthird\n- new\n\ny\n1. ok\n\n!"
    );
    assert_eq!(view(&engine, "showPre").await?, "hi  already  afteragainok");
    let doc = named(&engine, "Html", HTML, "showTags").await?;
    assert!(
        doc.contains("`input` – description\n1. X\n2. Y\n\n |"),
        "{doc}"
    );
    assert!(
        doc.ends_with(" – bad\n- bad\n\n |\n| \nSince:\n | \n- one\n\n |"),
        "{doc}"
    );
    Ok(())
}

#[tokio::test]
async fn the_last_doc_token_attaches_across_comments_and_blank_lines() -> Result<()> {
    let (root, engine) = setup()?;
    const TEXT: &str =
        include_str!("../../../../../tests/fixtures/navigation/javadoc/Attached.java");
    fs::write(root.path().join("src/check/Attached.java"), TEXT)?;
    for (method, body) in [
        ("showComment", "attaches"),
        ("showAnnotation", "attaches"),
        ("showLineGap", "attaches"),
        ("showBlock", "attaches"),
        ("showTwo", "second"),
        ("showBanner", ""),
        ("showStars", "*************** Heading"),
        ("showVoid", ""),
        ("showInside", "Text `/** comment start` and end."),
        ("showEndOfLine", "end of field?"),
    ] {
        assert_eq!(
            named(&engine, "Attached", TEXT, method).await?,
            body,
            "{method}"
        );
    }
    let body = named(&engine, "Attached", TEXT, "showAfterAnnotation").await?;
    assert!(body.ends_with("Before annotation"), "{body}");
    Ok(())
}

#[tokio::test]
async fn class_sections_place_type_parameters_after_author_and_leave_custom_labels_plain()
-> Result<()> {
    let (root, engine) = setup()?;
    const TEXT: &str =
        include_str!("../../../../../tests/fixtures/navigation/javadoc/ClassOrder.java");
    fs::write(root.path().join("src/check/ClassOrder.java"), TEXT)?;
    let value = engine
        .call(
            "get_symbol_info",
            json!({"filePath":"src/check/ClassOrder.java","line":11,"column":14}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        value["documentation"]
            .as_str()
            .unwrap()
            .splitn(3, '\n')
            .nth(2),
        Some(
            "Type.\n\n| \nDeprecated\n | \nNever\n |\n| --- | --- |\n| \nSince:\n | \n1.0\n |\n| \nSee Also:\n | \n[`String`](psi_element://java.lang.String)\n |\n| \nVersion:\n | \n2\n |\n| \nAuthor:\n | \nPerson\n |\n| \nType parameters:\n | `<T>` – type |\n| \ncustom\n | \nMyTag\n |"
        )
    );
    Ok(())
}

#[tokio::test]
async fn sections_follow_the_provider_for_each_kind_of_declaration() -> Result<()> {
    let (root, engine) = setup()?;
    const TEXT: &str =
        include_str!("../../../../../tests/fixtures/navigation/javadoc/Sections.java");
    fs::write(root.path().join("src/check/Sections.java"), TEXT)?;
    let api = "| \nAPI Note:\n | \nAPI\n |";
    let requirements = "| \nImplementation\nRequirements:\n | \nSpec\n |\n| \nImplementation\nNote:\n | \nNote\n |";
    let custom = "| \nunknown\n | \nabc\n |\n| \nexample\n | \ncode\n |\n| \nunknown\n | \ndef\n |";
    let see = "| \nSee Also:\n | \n[`String`](psi_element://java.lang.String)\n |";
    let version = "| \nVersion:\n | \nOne\n |\n| \nAuthor:\n | \nTom\n |";
    for (line, column, prefix, params) in [
        (19, 14, "Type.", "\n| \nType parameters:\n | `<A>` – what |"),
        (56, 18, "Field.", ""),
    ] {
        let result = engine
            .call(
                "get_symbol_info",
                json!({"filePath":"src/check/Sections.java","line":line,"column":column}),
                Default::default(),
            )
            .await?;
        let expected = format!(
            "{prefix}\n\n{api}\n| --- | --- |\n{requirements}\n| \nDeprecated\n | \nold\n |\n| \nSince:\n | \n1, 2\n |\n{see}\n{version}{params}\n{custom}"
        );
        assert!(
            result["documentation"]
                .as_str()
                .unwrap()
                .ends_with(&expected),
            "{result}"
        );
    }
    let method = named(&engine, "Sections", TEXT, "showAll").await?;
    assert!(method.ends_with(&format!("Method.\n\n| \nDeprecated\n | \nold\n |\n| --- | --- |\n| \nParams:\n | `value` – input |\n| \nReturns:\n | \noutput\n |\n| \nSince:\n | \n1, 2\n |\n{version}\n{api}\n{requirements}\n{see}\n{custom}")), "{method}");
    assert!(
        named(&engine, "Sections", TEXT, "showOnly")
            .await?
            .ends_with(&format!("{see}\n| --- | --- |"))
    );
    Ok(())
}

const DETAILS: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/Details.java");

#[tokio::test]
async fn single_multi_and_inline_tags_follow_their_own_selection_rules() -> Result<()> {
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Details.java"), DETAILS)?;
    let repeated = named(&engine, "Details", DETAILS, "showRepeated").await?;
    assert!(repeated.ends_with("Title.\n\n| \nDeprecated\n | \nold\n |\n| --- | --- |\n| \nParams:\n | `value` – one |\n| \nReturns:\n | \nA\n |\n| \nThrows:\n | \n[`Exception`](psi_element://java.lang.Exception) – First\n[`Exception`](psi_element://java.lang.Exception) – Last\n |\n| \nSince:\n | \nnow, later\n |\n| \nAuthor:\n | \nMe, You\n |\n| \nAPI Note:\n | \nTest\n |\n| \nSee Also:\n | \n[name](psi_element://java.lang.String),\n[`Object`](psi_element://java.lang.Object)\n |"),"{repeated}");
    let empty = named(&engine, "Details", DETAILS, "showEmpty").await?;
    assert!(empty.ends_with("| \nDeprecated\n | \n |\n| --- | --- |\n| \nParams:\n | `x` |\n| \nReturns:\n | \n |\n| \nSince:\n | \n |\n| \nVersion:\n | \n |\n| \nAuthor:\n | \n |\n| \nAPI Note:\n | \n |\n| \ncustom\n | \n |"),"{empty}");
    for (method, body) in [
        (
            "showReturn",
            "Returns automatically. more.\n\n| \nReturns:\n | \nautomatically\n |\n| --- | --- |\n| \nSince:\n | \n2\n |",
        ),
        (
            "showReturnPlus",
            "Returns automatically. more.\n\n| \nReturns:\n | \nB\n |\n| --- | --- |",
        ),
        (
            "showLate",
            "Text. Returns late. also two words.\n\n| \nReturns:\n | \nlate\n |\n| --- | --- |",
        ),
        (
            "showCode",
            "Plain\n```\n@Override\npublic void x() {}\n```\n\n| \nSince:\n | \n1\n |\n| --- | --- |",
        ),
        (
            "showPre",
            "Plaincode\n \n\n| \nSince:\n | \n1\n |\n| --- | --- |\n| \nOverride\n | \npublic void x() {}\n |",
        ),
    ] {
        assert_eq!(
            named(&engine, "Details", DETAILS, method).await?,
            body,
            "{method}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn whitespace_and_entity_decoding_apply_at_html_boundaries_only() -> Result<()> {
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Details.java"), DETAILS)?;
    for (method, expected) in [
        ("showInline", "Start **bold **_italic _end."),
        ("showInlineNoGap", "A** Bold **B _Nice_ after."),
        ("showIndex", "the word word here {@code X} ok."),
        ("showLiteral", "A text more `A` `B` `A ``B `."),
        ("showMixed", "text xx \n```\na < b\n```\n yy tail"),
        ("showPreMixed", "AAA\n```\nleft < right\n```\n`after` end"),
        (
            "showAnchors",
            "inline [ABC](https://example.test) [DEF](two) and **bold**.",
        ),
        (
            "showEntities",
            "Some & & \u{a0}A\u{a0} < ' &apos; &xx; © text.",
        ),
        (
            "showList",
            "words\n- **Bold** two\n- new\n\nthen\n1. more\n\n.",
        ),
        ("showHeading", "intro\n## Heading\nA\ntail"),
        ("showDl", "atermdefotherdend"),
    ] {
        assert_eq!(
            named(&engine, "Details", DETAILS, method).await?,
            expected,
            "{method}"
        );
    }
    assert_eq!(
        named(&engine, "Html", HTML, "showNaked").await?,
        "Before. if (a < b && x > y) foo();\n \n\n| \nReturns:\n | \ncode\n |\n| --- | --- |"
    );
    assert_eq!(
        named(&engine, "Html", HTML, "showCodePre").await?,
        "A\n```\nint x = 1;  // hi\n```"
    );
    Ok(())
}

mod links;

#[tokio::test]
async fn the_first_section_preserves_block_endings_and_adds_the_table_line() -> Result<()> {
    let (_root, engine) = setup()?;
    for (name, between) in [
        ("beforePlain", "\ntext\n\n"),
        ("beforeParagraph", "\ntext\n\n"),
        ("beforeBreak", "\ntext\n\n"),
        ("beforeTwice", "\ntext\n\n\n"),
        ("beforeList", "\n- item\n\n\n"),
        ("beforeOrdered", "\n1. item\n\n\n"),
        ("beforeQuote", "\n\n> text\n\n\n"),
        ("beforePre", "\ntext\n\n"),
        ("beforeCode", "\n```\nvalue\n```\n\n"),
        ("beforeTable", "\n\n| value |\n| --- |\n\n"),
        ("beforeTrailing", "\n- item\n\nafter\n\n"),
        ("beforeEmpty", "\n\n"),
    ] {
        let text = at(&engine, name).await?;
        assert!(
            text.ends_with(&format!(
                "{name}(){between}| \nSince:\n | \n2\n |\n| --- | --- |"
            )),
            "{name} {text:?}"
        );
    }
    Ok(())
}
