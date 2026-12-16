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
