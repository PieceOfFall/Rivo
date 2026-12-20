//! A filtered read-only SDK caller view may omit unrelated executable
//! statements, but must preserve every relevant source position and stub.
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{parse_call_source, parse_qualifier_source};

#[test]
fn qualifier_view_preserves_headers_nested_types_and_reference_locations() -> Result<()> {
    let budget = Budget::seconds(20);
    let body = "{int x = 1; /* } */ String text=\" } /* \"; untouched(x); }".repeat(100);
    let source = format!(
        r#"class Outer {{
    void work() {{ {body} }}
    void withLocal() {{ class Local {{ int id; }} }}
    void nested() {{ Runnable r=new Runnable() {{ public void run() {{ untouched(1); }} }}; }}
    void lambda() {{ Runnable r=() -> untouched(2); }}
    void ref() {{ Runnable r=this::anything; }}
    void ann() {{ @Deprecated String value=""; }}
    int target(String s) {{ if (s!=null) {{ return s.hashCode(); }} return 7; }}
    int untouched(int x) {{ return x; }}
    void anything() {{}}
}}"#
    );
    let all = parse_call_source(&source, &budget)?;
    let narrow = parse_qualifier_source(&source, "hashCode", &budget)?;
    let declarations = |unit: &rivo_syntax::Unit| {
        unit.symbols
            .iter()
            .filter(|s| s.kind != rivo_syntax::Kind::Local)
            .map(|s| (s.kind, s.name.clone(), s.at.start))
            .collect::<Vec<_>>()
    };
    assert_eq!(declarations(&all), declarations(&narrow));
    let sites = |unit: &rivo_syntax::Unit| {
        unit.refs
            .iter()
            .filter(|r| r.name == "hashCode")
            .map(|r| r.at)
            .collect::<Vec<_>>()
    };
    assert_eq!(sites(&all), sites(&narrow));
    assert_eq!(sites(&narrow).len(), 1);
    assert!(narrow.refs.len() < all.refs.len() / 2);
    assert_eq!(
        narrow.refs.iter().filter(|r| r.name == "untouched").count(),
        2
    );
    assert!(narrow.diagnostics.is_empty());
    Ok(())
}
