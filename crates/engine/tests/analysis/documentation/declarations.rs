//! Declaration rendering in JavaDocInfoGenerator and PsiFormatUtil.
use super::{Engine, Result, fs, json, markup::setup};
use std::sync::Arc;

const SHAPES: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/Shapes.java");
const TYPED: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/Typed.java");
const CHAIN: &str = include_str!("../../../../../tests/fixtures/navigation/javadoc/Chain.java");

async fn at(engine: &Arc<Engine>, file: &str, source: &str, name: &str) -> Result<String> {
    let (row, col) = source
        .lines()
        .enumerate()
        .find_map(|(i, line)| {
            if !line.contains("// probe") {
                return None;
            }
            Some((i + 1, line.find(name)? + 1))
        })
        .unwrap_or_else(|| panic!("missing probe {name}"));
    let response = engine
        .call(
            "get_symbol_info",
            json!({
                "filePath": format!("src/check/{file}.java"), "line": row, "column": col
            }),
            Default::default(),
        )
        .await?;
    Ok(response["documentation"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn javadoc_uses_display_modifiers_and_keeps_explicit_object_bounds() -> Result<()> {
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Shapes.java"), SHAPES)?;
    for (name, yes, no) in [
        ("name(", "public\u{a0}", "default"),
        ("example(", "public\u{a0}void", "synchronized"),
        ("shared(", "public static\u{a0}", "default"),
        ("accept(", "public abstract\u{a0}void", "static"),
        ("local(", "private\u{a0}void", "default"),
        ("Shapes<", "C extends [\n", "D>"),
        ("Plain<", "Plain<\n    A extends", "Object"),
        ("Marked<", "K extends [\n", "@Mark"),
        ("value(", "check.Marked< K extends", "@Mark"),
    ] {
        let doc = at(&engine, "Shapes", SHAPES, name).await?;
        assert!(doc.contains(yes) && !doc.contains(no), "{name}: {doc}");
    }
    Ok(())
}

fn link(name: &str) -> String {
    format!("[\n```\n{name}\n```\n](psi_element://check.{name})")
}

#[tokio::test]
async fn type_use_annotations_stay_on_bounds_arguments_returns_and_array_dimensions() -> Result<()>
{
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Typed.java"), TYPED)?;
    let mark = link("Mark");
    let hint = link("Hint");
    let control = link("Control");
    let both = link("Both");
    let nb = '\u{a0}';
    for (name, pieces) in [
        (
            "Typed<",
            vec![
                format!("K extends @{hint}{nb}"),
                format!("V extends @{mark}{nb}"),
                format!("Comparable)<@{mark}{nb}V>"),
            ],
        ),
        (
            "single(",
            vec![
                format!("public{nb}@{hint}{nb}V"),
                format!("@{mark}{nb}K{nb}key"),
            ],
        ),
        (
            "declared(",
            vec![format!("@{control}{nb}\npublic abstract{nb}@{mark}{nb}")],
        ),
        ("dual(", vec![format!("public abstract{nb}@{both}{nb}")]),
        ("generic(", vec![format!("<X>{nb}@{mark}{nb}X")]),
        (
            "nested(",
            vec![
                format!("List)<@{mark}{nb}V>"),
                format!("? extends @{mark}{nb}V>"),
            ],
        ),
        (
            "array(",
            vec![
                format!("String){nb}@{hint}{nb}[]{nb}array("),
                format!("String){nb}@{hint}{nb}[]{nb}input"),
            ],
        ),
    ] {
        let doc = at(&engine, "Typed", TYPED, name).await?;
        for piece in pieces {
            assert!(doc.contains(&piece), "{name} missing {piece}: {doc}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn class_parameter_tags_need_a_local_doc_then_follow_direct_bases_by_position() -> Result<()>
{
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Chain.java"), CHAIN)?;
    for (name, words) in [
        (
            "Inherited<",
            "`<S>` – Parent class.\n`<T>` – Secondary class.",
        ),
        (
            "Mixed<",
            "`<S>` – Explicit Parent class. .\n`<T>` – Secondary class.",
        ),
        ("Empty<", ""),
        ("Further<", ""),
        (
            "Mapped<",
            "`<P>` – Left interface.\n`<Q>` – Right interface.",
        ),
        ("MappedList<", "`<U>` – the type of elements in this list"),
        (
            "Mapping<",
            "`<K>` – the type of keys maintained by this map\n`<V>` – the type of mapped values",
        ),
    ] {
        if matches!(name, "MappedList<" | "Mapping<") && rivo_toolchain::jdk::java_home().is_none()
        {
            continue;
        }
        let doc = at(&engine, "Chain", CHAIN, name).await?;
        assert_eq!(
            doc.contains("Type parameters:"),
            !words.is_empty(),
            "{name}: {doc}"
        );
        assert!(doc.contains(words), "{name}: {doc}");
    }
    Ok(())
}

#[tokio::test]
async fn indent_uses_normal_relative_blocks_when_detection_is_stable() -> Result<()> {
    for (step, other, expected) in [
        ("  ", "  ", 2),
        (" ", " ", 1),
        ("         ", "         ", 4),
        ("\t", "\t", 4),
        ("    ", "  ", 4),
    ] {
        let (root, engine) = setup()?;
        let mut source =
            "package check;\nabstract class Sample<X extends Object,Y extends Number> { // probe\n"
                .to_owned();
        for i in 0..18 {
            let prefix = if i < 10 { step } else { other };
            source.push_str(&format!(
                "{prefix}public abstract int entry{i}(int value);\n"
            ));
        }
        source.push_str(&format!(
            "{step}public abstract int read(int value); // probe\n}}\n"
        ));
        fs::write(root.path().join("src/check/Sample.java"), &source)?;
        for (target, tail) in [("Sample<", "X extends"), ("read(", "int\u{a0}value")] {
            let doc = at(&engine, "Sample", &source, target).await?;
            assert!(
                doc.contains(&format!("\n{}{tail}", " ".repeat(expected))),
                "{step:?}, {other:?}: {doc}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn javadoc_type_headers_include_synthetic_bases_explicit_permits_and_outer_names()
-> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (root, engine) = setup()?;
    const SOURCE: &str =
        include_str!("../../../../../tests/fixtures/navigation/javadoc/Kinds.java");
    fs::write(root.path().join("src/check/Kinds.java"), SOURCE)?;
    for (name, expected, absent) in [
        (
            "Flag",
            "@interface Flag\nextends [\n```\njava.lang.annotation.Annotation",
            "implements",
        ),
        (
            "RecordPair<",
            "record RecordPair<X>\nextends [\n```\nRecord",
            "java.lang.Enum",
        ),
        ("Level", "enum Level\nimplements", "extends"),
        (
            "Parent permits",
            "sealed class Parent\npermits [\n```\nAlpha",
            "extends",
        ),
        ("Numbers", "sealed interface Numbers", "permits"),
        (
            "Shape",
            "static final class Owner.Shape",
            "psi_element://check.Owner",
        ),
    ] {
        let doc = at(&engine, "Kinds", SOURCE, name).await?;
        assert!(
            doc.contains(expected) && !doc.contains(absent),
            "{name}: {doc}"
        );
    }
    Ok(())
}
