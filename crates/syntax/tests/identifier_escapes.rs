//! Java Unicode escapes inside identifiers retain raw byte and UTF-16 coordinates.
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Kind, Lang, parse};

#[test]
fn escaped_identifier_names_compare_by_java_spelling_but_retain_their_raw_spans() -> Result<()> {
    let source = r#"class Escaped {
    int \u03c0;
    String \uu006eame(int \u6570) {
        int n = π + \u03c0 + 数;
        return "\u03c0" + n; // \u03c0
    }
}"#;
    let unit = parse(Lang::Java, source, &Budget::seconds(2))?;
    assert!(unit.diagnostics.is_empty(), "{:?}", unit.diagnostics);
    let field = unit.symbols.iter().find(|s| s.kind == Kind::Field).unwrap();
    assert_eq!(field.name, "π");
    assert_eq!(&source[field.at.range()], r"\u03c0");
    let method = unit
        .symbols
        .iter()
        .find(|s| s.kind == Kind::Method)
        .unwrap();
    assert_eq!(method.name, "name");
    assert_eq!(method.params[0].name, "数");
    let targets = unit
        .refs
        .iter()
        .filter(|s| s.name == "π")
        .collect::<Vec<_>>();
    assert_eq!(targets.len(), 2);
    assert_eq!(&source[targets[0].at.range()], "π");
    assert_eq!(&source[targets[1].at.range()], r"\u03c0");
    assert_eq!(targets[1].at.column, 21);
    assert_eq!(
        unit.refs.iter().find(|r| r.name == "数").unwrap().at.column,
        30
    );
    Ok(())
}

#[test]
fn recovery_does_not_turn_invalid_escapes_or_leading_digits_into_legal_identifiers() -> Result<()> {
    for ident in [
        r"\u0031invalid",
        r"\u2000",
        r"\u0z01",
        r"\\u006eame",
        r"\u0069f",
    ] {
        let text = format!("class Check {{ int {ident}=0; }}");
        let unit = parse(Lang::Java, &text, &Budget::seconds(2))?;
        assert!(!unit.diagnostics.is_empty(), "{ident}");
    }
    Ok(())
}
