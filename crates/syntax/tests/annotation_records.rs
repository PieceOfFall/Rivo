use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Kind, Lang, parse, parse_call_source, parse_library, syntax_tree};

const SURFACE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/inspections/visibility/annotation-member/Surface.java"
));

#[test]
fn annotation_members_keep_their_owner_and_source_offsets_in_all_views() -> Result<()> {
    let budget = Budget::seconds(3);
    let tree = syntax_tree(Lang::Java, SURFACE, &budget)?;
    let root = tree.root_node();
    assert!(!root.has_error(), "{}", root.to_sexp());
    for unit in [
        parse(Lang::Java, SURFACE, &budget)?,
        parse_library(Lang::Java, SURFACE, &budget)?,
        parse_call_source(SURFACE, &budget)?,
    ] {
        assert!(unit.diagnostics.is_empty(), "{:?}", unit.diagnostics);
        let (id, item) = unit
            .symbols
            .iter()
            .enumerate()
            .find(|(_, s)| s.kind == Kind::Record && s.name == "Item")
            .unwrap();
        let owner = &unit.symbols[item.owner.unwrap() as usize];
        assert_eq!(
            (owner.kind, owner.name.as_str()),
            (Kind::Annotation, "Surface")
        );
        assert_eq!(&SURFACE[item.at.range()], "Item");
        assert_eq!(item.params.len(), 1);
        let component = &item.params[0];
        assert_eq!(component.ty, "Choice");
        assert_eq!(component.name, "key");
        assert_eq!(&SURFACE[component.at.range()], "key");
        assert_eq!((component.at.line, component.at.column), (13, 24));
        let members = unit
            .symbols
            .iter()
            .filter(|s| s.owner == Some(id as u32) && s.kind.callable())
            .map(|s| (s.kind, s.name.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            members,
            [
                (Kind::Constructor, "Item"),
                (Kind::Method, "value"),
                (Kind::Method, "key"),
            ]
        );
    }
    Ok(())
}

#[test]
fn contextual_record_keyword_does_not_consume_annotation_elements() -> Result<()> {
    let java = r#"@interface Meta {
    String record() default "record Missing(int x) {}";
    /* record Ghost(int x) {} */
    public static record Pair<T>(T left, T right) implements java.io.Serializable {}
    @interface More { record Empty() {} }
    int after() default 1;
}
class Holder { record Plain(String name) {} }
record Outer() {}"#;
    let unit = parse(Lang::Java, java, &Budget::seconds(3))?;
    assert!(unit.diagnostics.is_empty(), "{:?}", unit.diagnostics);
    let records = unit
        .symbols
        .iter()
        .filter(|s| s.kind == Kind::Record)
        .map(|s| {
            let owner = s.owner.map(|i| unit.symbols[i as usize].name.as_str());
            (s.name.as_str(), owner)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        records,
        [
            ("Pair", Some("Meta")),
            ("Empty", Some("More")),
            ("Plain", Some("Holder")),
            ("Outer", None),
        ]
    );
    let methods = unit
        .symbols
        .iter()
        .filter(|s| s.kind == Kind::Method)
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(methods, ["record", "after"]);
    Ok(())
}

#[test]
fn invalid_members_still_produce_syntax_errors() -> Result<()> {
    let budget = Budget::seconds(3);
    for java in [
        "@interface Meta { record Item {} }",
        "@interface Meta { record Item(int x, ) {} }",
        "@interface Meta { int value() { return 1; } }",
        "@interface Meta { record Item(int x) { }",
    ] {
        let tree = syntax_tree(Lang::Java, java, &budget)?;
        assert!(tree.root_node().has_error(), "{java}");
    }
    Ok(())
}
