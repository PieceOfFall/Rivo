//! Owner scans operate on named elements before asking the language
//! provider for their nearest callable declaration.
use super::{Config, Engine, OUT, Result, calls, fs, json};

#[tokio::test]
async fn named_descendants_include_parameters_locals_and_field_initializers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Acceptor.java"),
        r#"package slots;
class Acceptor {
    String dispatch(String inputValue) {
        final String localDetail = inputValue.trim();
        return localDetail;
    }
    void relay(int marker) { int usedCount = marker; }
    int sumValue;
    interface Send<T> { T compute(T payload); }
    Send<String> action = new Send<String>() {
         public String compute(String param) {return helperTag(param);}
         String helperTag(String thing) {return thing;}
    };
}"#,
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for (name, target) in [
        ("inputValue()", "dispatch(String)"),
        ("localDetail()", "dispatch(String)"),
        ("marker()", "relay(int)"),
        ("usedCount()", "relay(int)"),
        ("payload()", "compute(T)"),
        ("helperTag()", "helperTag(String)"),
        ("helperTag(String)", "helperTag(String)"),
        ("param()", "compute(String)"),
        ("thing()", "helperTag(String)"),
    ] {
        let q = format!("slots.Acceptor.{name}");
        let out = calls(&e, &q, OUT, json!({"depth":0})).await?;
        assert_eq!(
            out,
            format!("└─ + {target} [filePath=\"Acceptor.java\", treePath=[]]"),
            "{q}"
        );
    }
    for name in [
        "inputValue",
        "localDetail",
        "usedCount",
        "sumValue()",
        "Send()",
        "action()",
        "action.helperTag(String)",
    ] {
        let q = format!("slots.Acceptor.{name}");
        let error = calls(&e, &q, OUT, json!({"depth":0})).await.unwrap_err();
        assert!(
            error.to_string().starts_with("No callable symbol found"),
            "{q} {error}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn java_owner_scan_spends_its_window_on_syntax_including_trivia() -> Result<()> {
    let dir = tempfile::tempdir()?;
    // The two last admitted parameters were at PSI positions 4998 and
    // 4997 respectively in the pinned build. Both following scans stop
    // before visiting the parameter, with only 712 or 623 fields.
    for (n, count, sep) in [(0, 711, ""), (1, 712, ""), (2, 622, " "), (3, 623, " ")] {
        let mut text = format!("package caps; class Cap{n} {{ ");
        for i in 0..count {
            text.push_str(&format!("int v{i};{sep}"));
        }
        text.push_str("void grab(int zebraProbe) {} }");
        fs::write(dir.path().join(format!("Cap{n}.java")), text)?;
    }
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for n in 0..4 {
        let q = format!("caps.Cap{n}.zebraProbe()");
        let result = calls(&e, &q, OUT, json!({"depth":0})).await;
        if n % 2 == 0 {
            assert!(result?.contains("grab(int)"), "{q}");
        } else {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .starts_with("No callable symbol found"),
                "{q}"
            );
        }
        // Direct lookup and the complete model are outside this window.
        let direct = format!("caps.Cap{n}.grab(int)");
        assert!(
            calls(&e, &direct, OUT, json!({"depth":0}))
                .await?
                .contains("grab(int)")
        );
    }
    Ok(())
}

#[tokio::test]
async fn documentation_can_exhaust_the_owner_budget_even_in_a_small_tree() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let fields = [
        ("/** @since 1.0 */ int v$; ", 262),                    // 4999
        ("/**\n * A value.\n * @since 1.0\n */ int v$; ", 207), // 4989
        ("/// cost\nint v$; ", 383),                            // 5000, inclusive
        ("/** @return total */ int v$; ", 292),                 // 4985
    ];
    for n in 0..10 {
        let mut text = format!("package caps; class Cap{n} {{ ");
        if let Some((pattern, count)) = fields.get(n / 2) {
            for i in 0..count + n % 2 {
                text.push_str(&pattern.replace('$', &i.to_string()));
            }
        } else {
            // Only one field, with a single comment spanning many lines.
            text.push_str("/**\n");
            text.push_str(&" * value\n".repeat(1655 + n % 2));
            text.push_str(" */ int v0; ");
        }
        text.push_str("void grab(int zebraProbe) {} }");
        fs::write(dir.path().join(format!("Cap{n}.java")), text)?;
    }
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for n in 0..10 {
        let q = format!("caps.Cap{n}.zebraProbe()");
        let result = calls(&e, &q, OUT, json!({"depth":0})).await;
        if n % 2 == 0 {
            assert!(result?.contains("grab(int)"), "{q}");
        } else {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .starts_with("No callable symbol found"),
                "{q}"
            );
        }
    }
    Ok(())
}
