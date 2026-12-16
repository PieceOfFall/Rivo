use rivo_core::Budget;
use rivo_syntax::{Expr, Lang, UseKind, parse};
#[test]
fn java_calls_link_receivers_and_argument_expressions_to_source_tokens() -> anyhow::Result<()> {
    let src = r#"package p;
import java.util.List;
class A {
  Service s;
  Result go(Integer id) {
    var local = this.s.load(id);
    // s.load(2)
    String x = "doNotCall()";
    local.clean();
    return s.load("x").finish(3L, true);
  }
}"#;
    let u = parse(Lang::Java, src, &Budget::seconds(2))?;
    let calls = u
        .refs
        .iter()
        .filter(|r| r.kind == UseKind::Call)
        .collect::<Vec<_>>();
    assert_eq!(
        calls.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
        ["load", "clean", "load", "finish"]
    );
    assert_eq!(
        calls[0].receiver,
        Expr::Ref(src.find("s.load").unwrap() as u32)
    );
    assert_eq!(
        calls[0].args.as_ref(),
        [Expr::Ref(src.find("id);").unwrap() as u32)]
    );
    assert_eq!(calls[2].args.as_ref(), [Expr::Typed("String".into())]);
    assert_eq!(
        calls[3].args.as_ref(),
        [Expr::Typed("long".into()), Expr::Typed("boolean".into())]
    );
    assert_eq!(calls[3].receiver, Expr::Ref(calls[2].at.start));
    assert_eq!(
        u.symbols.iter().find(|s| s.name == "local").unwrap().value,
        Expr::Ref(calls[0].at.start)
    );
    assert_eq!(
        u.signature(calls[0].owner().unwrap() as usize),
        "p.A.go(Integer)"
    );
    assert!(
        u.refs
            .iter()
            .all(|r| r.name != "java" && r.name != "go" && r.name != "doNotCall")
    );
    Ok(())
}
#[test]
fn kotlin_call_arguments_preserve_receiver_and_literal_type() -> anyhow::Result<()> {
    let src = "fun pet(api: Repo) = api.fetch(\"p\")\n";
    let u = parse(Lang::Kotlin, src, &Budget::seconds(2))?;
    let call = u.refs.iter().find(|r| r.kind == UseKind::Call).unwrap();
    assert_eq!(call.name, "fetch");
    assert_eq!(call.receiver, Expr::Ref(src.rfind("api").unwrap() as u32));
    assert_eq!(call.args.as_ref(), [Expr::Typed("String".into())]);
    Ok(())
}

#[test]
#[cfg(target_pointer_width = "64")]
fn bound_the_per_reference_footprint_for_million_reference_indices() {
    let bytes = std::mem::size_of::<rivo_syntax::Reference>();
    assert!(bytes <= 64, "{bytes} bytes per source reference");
}

#[test]
fn functional_arguments_point_directly_to_nested_source_sites() -> anyhow::Result<()> {
    use rivo_syntax::{FunctionalKind, FunctionalTarget};
    let source = "class A { void start() { accept(find(a -> a)::get, X::new); } }";
    let u = parse(Lang::Java, source, &Budget::seconds(2))?;
    for (name, index, token) in [
        ("find", 0, "a ->"),
        ("accept", 0, "get,"),
        ("accept", 1, "new"),
    ] {
        let call = u.refs.iter().find(|r| r.name == name).unwrap();
        let Expr::Functional(offset) = call.args[index] else {
            panic!("missing target")
        };
        assert_eq!(offset as usize, source.find(token).unwrap());
        let site = u.functional_site(offset).expect("functional expression");
        assert!(
            matches!(site.target, FunctionalTarget::Argument {call: c, index: i}
            if c == call.at.start && i as usize == index)
        );
        assert_eq!(
            matches!(site.kind, FunctionalKind::Lambda(1)),
            name == "find"
        );
    }
    assert!(u.functional_site(0).is_none());
    Ok(())
}
