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

#[test]
fn qualifier_view_keeps_fully_bound_candidate_bodies_and_original_byte_offsets() -> Result<()> {
    let budget = Budget::seconds(20);
    let source = r#"record Data(String label) {
    Data { if (label == null) throw new IllegalArgumentException(); }
    static void skip() throws java.io.IOException {
        String s = "é💡\"}"; char c='\''; // a }
        if (s.length()>1) { ignored(s); }
    }
    int read() {
        String k = label.substring(1);
        return k.hashCode();
    }
    static void ignored(String text) {}
}"#;
    let all = parse_call_source(source, &budget)?;
    let narrow = parse_qualifier_source(source, "hashCode", &budget)?;
    assert!(all.diagnostics.is_empty(), "{:?}", all.diagnostics);
    assert!(narrow.diagnostics.is_empty());
    assert!(all.refs.iter().any(|r| r.name == "ignored"));
    assert!(!narrow.refs.iter().any(|r| r.name == "ignored"));
    for name in ["substring", "hashCode"] {
        let site = |unit: &rivo_syntax::Unit| unit.refs.iter().find(|r| r.name == name).unwrap().at;
        assert_eq!(site(&all), site(&narrow));
        let at = site(&narrow);
        assert_eq!(&source[at.start as usize..at.end as usize], name);
    }
    assert!(narrow.symbols.iter().any(|s| s.name == "k"));
    assert_eq!(all.hash, narrow.hash);
    Ok(())
}

#[test]
fn uncertain_qualifier_ranges_fall_back_to_the_complete_caller_view() -> Result<()> {
    let budget = Budget::seconds(20);
    for extra in [
        "String s = \"\"\"\n } text\n\"\"\";",
        r"int \u0061 = 1;",
        "void open() {",
        "/* unclosed",
        "String s = \"invalid;",
        "void broken(} {}",
    ] {
        let source = format!("class A {{ void first() {{ unrelated(42); }} {extra} }}");
        let all = parse_call_source(&source, &budget)?;
        let narrow = parse_qualifier_source(&source, "abc", &budget)?;
        assert_eq!(format!("{narrow:?}"), format!("{all:?}"), "{extra}");
    }
    Ok(())
}

fn navigation_surface(unit: &rivo_syntax::Unit) -> Vec<String> {
    let mut rows = vec![format!("{} {:?}", unit.package, unit.imports)];
    for (i, symbol) in unit.symbols.iter().enumerate() {
        // Locals in initializer blocks have a type owner, but have no
        // member in the class file for Mirror::span to navigate from.
        if symbol.kind == rivo_syntax::Kind::Local {
            continue;
        }
        let mut index = Some(i as u32);
        while let Some(id) = index {
            let s = &unit.symbols[id as usize];
            if unit.is_local_type(id) || s.is_anonymous() || (id as usize != i && !s.kind.is_type())
            {
                break;
            }
            index = s.owner;
            if index.is_none() {
                let bounds = symbol
                    .type_params
                    .iter()
                    .map(|p| (p, unit.first_bound(symbol, p)))
                    .collect::<Vec<_>>();
                let parameters = symbol
                    .params
                    .iter()
                    .map(|p| (&p.name, &p.ty))
                    .collect::<Vec<_>>();
                rows.push(format!(
                    "{} {:?} {:?} {:?} {:?}",
                    unit.fqn(i),
                    symbol.kind,
                    symbol.declaration,
                    bounds,
                    parameters
                ));
            }
        }
    }
    rows
}

#[test]
fn source_mirrors_preserve_owner_paths_erasure_and_exact_spans() -> Result<()> {
    use rivo_syntax::{Lang, parse_java_mirror, parse_library};
    let budget = Budget::seconds(15);
    let fields = "int a=7; System.out.println(a);\n".repeat(300);
    let text = format!(
        r#"package demo;
import java.util.List;
class Parent<T extends Number> {{
   /** A method before the target. */ void longBody() {{ {fields} }}
   void local() {{ class Nested {{ void target() {{}} }} }}
   Object anonymous() {{ return new Object(){{ void target() {{}} }}; }}
   class Nested<K extends T> {{
     /** Attached. */ @Deprecated <E extends K> void target(E e,List<String>... more) {{ String s="🌍"; /* ) }} */ }}
     int target() {{return 42;}}
   }}
   interface Names {{ void target(int n); }}
   static {{ int first = 1; System.out.println(first); }}
   int first, second;
}}
class Other {{ Other() {{ this(2); }} Other(int x) {{}} }}
"#
    );
    for input in [
        text.clone(),
        text.replace('\n', "\r\n"),
        text.replace("42", r"\u0034\u0032"),
        text.replace("🌍", "\"\"\""),
    ] {
        let complete = parse_library(Lang::Java, &input, &budget)?;
        let mirror = parse_java_mirror(&input, &budget)?;
        assert_eq!(navigation_surface(&mirror), navigation_surface(&complete));
        assert_eq!(complete.hash, mirror.hash);
        assert!(mirror.refs.is_empty());
        assert!(mirror.java_fragments.is_empty());
    }
    Ok(())
}
