use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Lang, parse};

#[test]
fn java8_result_and_parameter_type_paths_follow_jvm_outermost_first_order() -> Result<()> {
    let code = r#"class Mixed {
        @Leaf String @Row [] @Inner [] get(String @Rest [] value @Outer []) @Table [];
        java.lang.@Qualified String name();
        java.util.List<@Nested String[]> unrelated();
        @Element String[] items();
        String plain();
    }"#;
    let unit = parse(Lang::Java, code, &Budget::seconds(2))?;
    assert!(unit.diagnostics.is_empty(), "{:?}", unit.diagnostics);
    let get = &unit.symbols[1];
    assert_eq!(get.annotations[0].name, "Leaf");
    let result = unit.type_annotations(get.at).unwrap();
    assert_eq!((result.dimensions, result.postfix), (3, 1));
    let actual = result
        .explicit
        .iter()
        .map(|(d, a)| (*d, a.name.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(actual, [(0, "Table"), (1, "Row"), (2, "Inner")]);
    let parameter = unit.type_annotations(get.params[0].at).unwrap();
    assert_eq!((parameter.dimensions, parameter.postfix), (2, 1));
    assert_eq!(parameter.explicit[0].1.name, "Outer");
    assert_eq!(parameter.explicit[1].1.name, "Rest");
    let name = unit.type_annotations(unit.symbols[2].at).unwrap();
    assert_eq!(name.dimensions, 0);
    assert_eq!(name.explicit[0].1.name, "Qualified");
    assert!(unit.type_annotations(unit.symbols[3].at).is_none());
    let items = unit.type_annotations(unit.symbols[4].at).unwrap();
    assert_eq!(items.dimensions, 1);
    assert!(items.explicit.is_empty());
    assert!(unit.type_annotations(unit.symbols[5].at).is_none());
    Ok(())
}
