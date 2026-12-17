//! Interfaces consume type-search slots even though they have no constructor.
use super::{Config, Engine, OUT, Result, alternatives, calls, fs, json};
use std::fmt::Write;

fn service(fragment: &str, interfaces: usize) -> Result<String> {
    let mut source = String::from("package limits;\n");
    for n in 0..interfaces {
        writeln!(source, "interface T{fragment}Item{n} {{}}")?;
    }
    writeln!(source, "class Service{} {{", fragment.to_uppercase())?;
    for n in 0..8 {
        writeln!(source, "    void {fragment}Call{n}() {{}}")?;
    }
    source.push('}');
    Ok(source)
}

#[tokio::test]
async fn retain_project_constructors_and_give_methods_only_the_remaining_slots() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("ServiceQZX.java"), service("qzx", 496)?)?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    let methods: Vec<_> = (0..8)
        .map(|n| format!("limits.ServiceQZX.qzxCall{n}()"))
        .collect();
    for term in ["qzx", "QZX"] {
        let hits = alternatives(&e, term).await?;
        assert_eq!(hits[0], "limits.ServiceQZX()", "{term} {hits:?}");
        assert_eq!(hits[1..], methods[..3], "{term} {hits:?}");
    }
    assert_eq!(alternatives(&e, "limits.ServiceQZX.qzx").await?, methods);
    Ok(())
}

#[tokio::test]
async fn the_last_available_type_slot_can_be_the_only_callable_match() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("ServiceQZJ.java"), service("qzj", 499)?)?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for term in ["qzj", "QZJ"] {
        let root = calls(&e, term, OUT, json!({"depth":0})).await?;
        assert!(root.starts_with("└─ + ServiceQZJ()"), "{term} {root}");
    }
    assert_eq!(alternatives(&e, "limits.ServiceQZJ.qzj").await?.len(), 8);
    Ok(())
}

#[tokio::test]
async fn non_callable_fields_consume_slots_in_name_order_before_methods_are_selected() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let mut source = service("qzx", 496)?;
    source.pop();
    source.push_str("int qzxAmount; int qzxBalance; int qzxTotal; }");
    fs::write(dir.path().join("ServiceQZX.java"), source)?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    assert_eq!(
        alternatives(&e, "qzx").await?,
        ["limits.ServiceQZX()", "limits.ServiceQZX.qzxCall0()"]
    );
    assert_eq!(alternatives(&e, "limits.ServiceQZX.qzx").await?.len(), 8);
    Ok(())
}

#[tokio::test]
async fn an_unqualified_prefix_competes_with_a_mixed_case_method_before_truncation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut source = service("qzx", 496)?;
    source.pop();
    source.push_str("int qzxAmount0, qzxAmount1, qzxAmount2; void queryZoneXray() {} }");
    fs::write(dir.path().join("ServiceQZX.java"), source)?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    let class = calls(&e, "qzx", OUT, json!({"depth":0})).await?;
    assert!(class.starts_with("└─ + ServiceQZX()"), "{class}");
    assert_eq!(
        alternatives(&e, "QZX").await?,
        ["limits.ServiceQZX()", "limits.ServiceQZX.queryZoneXray()"]
    );
    Ok(())
}

#[tokio::test]
async fn the_symbol_window_also_contains_types_in_short_name_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut source = String::from("package capacity;\n");
    let mut methods = String::from("class Handlers {\n");
    let layouts = [
        ("evalqs", 248, 0, 2),
        ("evalqz", 242, 3, 5),
        ("evalqj", 230, 7, 8),
        ("evalqw", 250, 0, 0),
        ("evalqp", 0, 2, 8),
    ];
    for (key, early, fields, _) in layouts {
        for (word, count) in [("Ahead", early), ("Tail", 250 - early)] {
            for i in 0..count {
                writeln!(source, "interface {key}{word}{i:03} {{}}")?;
            }
        }
        for i in 0..fields {
            writeln!(methods, "    int {key}Balance{i};")?;
        }
        for i in 0..8 {
            writeln!(methods, "    void {key}Call{i}() {{}}")?;
        }
    }
    fs::write(dir.path().join("Handlers.java"), source + &methods + "}\n")?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for (key, _, _, expected) in layouts {
        let choices: Vec<_> = (0..8)
            .map(|i| format!("capacity.Handlers.{key}Call{i}()"))
            .collect();
        if expected == 0 {
            let err = calls(&e, key, OUT, json!({"depth":0})).await.unwrap_err();
            assert!(err.to_string().contains("No callable symbol"), "{err}");
        } else {
            assert_eq!(alternatives(&e, key).await?, choices[..expected], "{key}");
        }
        assert_eq!(
            alternatives(&e, &format!("capacity.Handlers.{key}")).await?,
            choices
        );
    }
    Ok(())
}

#[tokio::test]
async fn an_implicit_constructor_from_a_qualified_type_precedes_method_matches() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Collect.java"),
        r#"package words;
class Collect {void subString() {}}
class StringMap { void substring() {} }
"#,
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    assert_eq!(
        alternatives(&e, "words.String").await?,
        [
            "words.StringMap()",
            "words.Collect.subString()",
            "words.StringMap.substring()"
        ]
    );
    Ok(())
}
