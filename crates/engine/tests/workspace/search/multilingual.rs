//! Search the same Java 8 declarations through both navigation tools.
use super::{Catalog, Config, Engine, Result, fs, json};

const OFFICE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/navigation/ordering/Office.java"
));

fn office() -> Result<Catalog> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Office.java"), OFFICE)?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    Ok(Catalog { _dir: dir, engine })
}

#[tokio::test]
async fn initials_use_a_contiguous_chinese_name_and_respect_qualification() -> Result<()> {
    let app = office()?;
    for (q, lines) in [
        ("yhfw", &[2, 12][..]),
        ("yhml", &[7]),
        ("dqyh", &[20]),
        ("cxjz", &[27]),
        ("zxjz", &[27]),
        ("YH", &[]),
        ("*yh", &[]),
        ("getyh", &[]),
        ("Office.yh", &[]),
        ("用户.xjyh", &[]),
        ("Office.用服", &[12]),
        ("カひ", &[31]),
        ("ひカ", &[32]),
        ("AB字", &[35, 36, 34]),
    ] {
        let (hits, more) = app.query(json!({"q":q})).await?;
        let expected = lines
            .iter()
            .map(|n| format!("Office:{n}"))
            .collect::<Vec<_>>();
        assert!(!more, "{q}");
        assert_eq!(hits, expected, "{q}");
    }
    Ok(())
}

#[tokio::test]
async fn qualified_calls_respect_script_transitions_and_literal_owners() -> Result<()> {
    let app = office()?;
    for (term, method) in [
        ("用服", "用户服务"),
        ("文路", "文件路径"),
        ("カひ", "カナひらがな"),
        ("API称", "接口API名称"),
    ] {
        let out = app.engine.call("analyze_calls", json!({"symbolFqn":format!("writing.Office.{term}"),"analysisKind":"OUTGOING_CALLS","depth":0}), Default::default()).await?;
        assert!(
            out.as_str()
                .unwrap_or_default()
                .contains(&format!("{method}()")),
            "{term} {out}"
        );
    }
    let err = app
        .engine
        .call(
            "analyze_calls",
            json!({"symbolFqn":"writing.Office.yhfw","analysisKind":"OUTGOING_CALLS","depth":0}),
            Default::default(),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("No callable symbol"), "{err}");
    Ok(())
}

fn lexicon() -> Result<Catalog> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Lexicon.java"),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/navigation/ordering/Lexicon.java"
        )),
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    Ok(Catalog { _dir: dir, engine })
}

#[tokio::test]
async fn simple_case_and_script_boundaries_are_shared_across_navigation_tools() -> Result<()> {
    let app = lexicon()?;
    for (q, line, method) in [
        ("Straß", 4, "Straße"),
        ("ßA", 9, "großArtig"),
        ("İN", 14, "İndex"),
        ("Ǆa", 23, "ǄABC"),
        ("कच", 26, "कंचन"),
        ("𐐀", 36, "𐐀Upper"),
    ] {
        let (hits, more) = app.query(json!({"q":q})).await?;
        assert_eq!(hits, [format!("Lexicon:{line}")], "{q}");
        assert!(!more);
        let tree = app.engine.call("analyze_calls", json!({
            "symbolFqn":format!("writing.Lexicon.{q}"),"analysisKind":"OUTGOING_CALLS","depth":0
        }), Default::default()).await?;
        assert!(
            tree.as_str()
                .is_some_and(|s| s.contains(&format!("{method}()"))),
            "{q} {tree}"
        );
    }
    for q in ["ΣE", "sArtig", "カナト", "𐐨U"] {
        let (hits, _) = app.query(json!({"q":q})).await?;
        assert!(hits.is_empty(), "{q} {hits:?}");
    }
    Ok(())
}

#[tokio::test]
async fn literal_hits_and_pinyin_fallbacks_keep_separate_start_scores() -> Result<()> {
    let app = lexicon()?;
    for (q, rows) in [
        ("yhfw", &[46, 43, 42, 38, 39, 40, 41][..]),
        ("yh", &[45, 46, 44, 43, 42, 38, 39, 40, 41]),
        ("έλ", &[19, 18]),
    ] {
        let (hits, _) = app.query(json!({"q":q})).await?;
        let expected = rows
            .iter()
            .map(|n| format!("Lexicon:{n}"))
            .collect::<Vec<_>>();
        assert_eq!(hits, expected, "{q}");
    }
    Ok(())
}

#[tokio::test]
async fn keyboard_layout_fallback_keeps_literal_hits_and_mixed_queries_distinct() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Layout.java"),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/navigation/ordering/Layout.java"
        )),
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    let app = Catalog { _dir: dir, engine };
    for (q, lines) in [
        ("ащк", &[5, 4][..]),
        ("пуеГыукИ", &[8]),
        ("пГФ", &[7, 9]),
        ("ыефке", &[15, 16]),
        ("Привет", &[12]),
        ("пуеU", &[]),
        ("Layout.пуе", &[]),
    ] {
        let (hits, _) = app.query(json!({"q":q})).await?;
        let expected = lines
            .iter()
            .map(|n| format!("Layout:{n}"))
            .collect::<Vec<_>>();
        assert_eq!(hits, expected, "{q}");
    }
    for (q, method) in [("пуеГыукИ", "getUserBalance"), ("ыефке", "ыефке")] {
        let tree = app
            .engine
            .call(
                "analyze_calls",
                json!({
                    "symbolFqn":q,"analysisKind":"OUTGOING_CALLS","depth":0
                }),
                Default::default(),
            )
            .await?;
        assert!(
            tree.as_str()
                .is_some_and(|s| s.contains(&format!("{method}()"))),
            "{q} {tree}"
        );
    }
    Ok(())
}
