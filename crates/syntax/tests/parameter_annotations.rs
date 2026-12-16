use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Lang, parse};

#[test]
fn spring_parameter_annotations_belong_only_to_the_declared_argument() -> Result<()> {
    let code = r#"package demo;
class Account {
  Account(@Qualifier("db") Store store, Log log) {}
  void handle(@PathVariable("user") int id, @RequestParam(required=false) String name) {}
}"#;
    let unit = parse(Lang::Java, code, &Budget::seconds(3))?;
    let ctor = &unit.symbols[1];
    let first = unit.parameter_annotations(&ctor.params[0]);
    assert_eq!(first[0].name, "Qualifier");
    assert_eq!(first[0].args, "\"db\"");
    assert!(unit.parameter_annotations(&ctor.params[1]).is_empty());
    let method = &unit.symbols[2];
    assert_eq!(
        unit.parameter_annotations(&method.params[0])[0].name,
        "PathVariable"
    );
    assert_eq!(
        unit.parameter_annotations(&method.params[1])[0].args,
        "required=false"
    );
    Ok(())
}

#[test]
fn kotlin_primary_constructor_and_parameter_use_site_annotations() -> Result<()> {
    let src = r#"package demo
class Account(@Qualifier("db") private val store: Store, val log: Log) {
    fun handle(@PathVariable("user") id: Int, name: String) {}
}"#;
    let unit = parse(Lang::Kotlin, src, &Budget::seconds(3))?;
    let class = &unit.symbols[0];
    assert_eq!(
        unit.parameter_annotations(&class.params[0])[0].args,
        "\"db\""
    );
    assert!(unit.parameter_annotations(&class.params[1]).is_empty());
    let m = unit.symbols.iter().find(|s| s.name == "handle").unwrap();
    assert_eq!(
        unit.parameter_annotations(&m.params[0])[0].name,
        "PathVariable"
    );
    assert!(unit.parameter_annotations(&m.params[1]).is_empty());
    Ok(())
}
