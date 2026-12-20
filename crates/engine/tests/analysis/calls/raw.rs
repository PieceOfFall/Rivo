//! Resolve Java 8 raw uses without erasing explicit arguments or lexical type variables.
use super::{Config, Engine, IN, OUT, Result, calls, fs, json};
const SOURCE: &str = include_str!("../../../../../tests/fixtures/navigation/generics/Legacy.java");

#[tokio::test]
async fn raw_classes_keep_their_leftmost_bound_and_inherited_members() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Legacy.java"), SOURCE)?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for (name, expected) in [
        ("Legacy.implicit", "Store.append(E)"),
        ("Legacy.explicit", "Store.append(E)"),
        ("Store.copy", "Store.append(E)"),
        ("Use.inherited", "Store.append(E)"),
        ("Use.raw", "Store.append(E)"),
        ("Use.typed", "Store.append(E)"),
        ("Use.number", "Store.append(E)"),
        ("Use.bounded", "Bounded.write(T)"),
        ("Use.other", "Bounded.write(String)"),
        ("Use.erased", "Use.parent(Marker)"),
        ("Use.concrete", "Use.parent(Detail)"),
    ] {
        let tree = calls(&engine, &format!("sample.{name}"), OUT, json!({"depth":1})).await?;
        assert!(
            tree.contains(&format!("treePath=[\"sample.{expected}\"]")),
            "{name}\n{tree}"
        );
    }
    let first = calls(&engine, "sample.Modern.append(E)", IN, json!({"depth":1})).await?;
    assert!(first.contains("sample.Legacy.implicit(Token)"), "{first}");
    assert!(
        !first.contains("sample.Legacy.explicit(Token)") && !first.contains("Use.inherited("),
        "{first}"
    );
    Ok(())
}

#[tokio::test]
async fn raw_formals_do_not_admit_unrelated_types_or_erase_a_typed_receiver() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Legacy.java"),
        format!(
            r#"{SOURCE}
class Invalid {{
    void wrong(Bounded b, Token t) {{ b.write(t); }}
    void typed(Store<Token> s, Marker m) {{ s.append(m); }}
}}
"#
        ),
    )?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    // With no applicable overload, IDEA keeps a sole declaration for
    // navigation. Multiple inapplicable candidates still have no target.
    let wrong = calls(&engine, "sample.Invalid.wrong", OUT, json!({"depth":1})).await?;
    assert_eq!(wrong.lines().count(), 1, "{wrong}");
    let typed = calls(&engine, "sample.Invalid.typed", OUT, json!({"depth":1})).await?;
    assert_eq!(typed.lines().count(), 2, "{typed}");
    assert!(
        typed.contains(r#"treePath=["sample.Store.append(E)"]"#),
        "{typed}"
    );
    let engine = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    for method in ["wrong", "typed"] {
        let tree = calls(
            &engine,
            &format!("sample.Invalid.{method}"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        assert!(
            !tree.contains("Bounded.write(") && !tree.contains("Store.append("),
            "{tree}"
        );
    }
    Ok(())
}
