//! Bare name search, word initials and abbreviated candidate ordering.
use super::{Config, Engine, OUT, Result, alternatives, calls, fs, json, members};

#[tokio::test]
async fn unqualified_lowercase_fragments_cross_method_words_without_changing_qualified_queries()
-> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Dispatch.java"),
        r#"package words;
class Dispatch {
    void planQueryEngine() {}
    void planQuickEntry() {}
    void planQuotaExit() {}
    void createPlanQueryEngine() {}
    void plan_query_entry() {}
    void planetQEntry() {}
    void placeQuarters() {}
    void arriveVoice() {}
    void rivetVoice() {}
}"#,
    )?;
    let e = Engine::new(&[root.path().into()], Config::default())?;
    let full = [
        "createPlanQueryEngine",
        "planQueryEngine",
        "planQuickEntry",
        "planQuotaExit",
        "plan_query_entry",
        "planetQEntry",
    ];
    for query in ["planqe", "Planqe", "words.Dispatch.planQE"] {
        assert_eq!(members(&e, query).await?, full, "{query}");
    }
    assert_eq!(
        members(&e, "plqeng").await?,
        ["createPlanQueryEngine", "planQueryEngine"]
    );
    // A contiguous three-letter fragment may start inside a word.
    let interior = members(&e, "rivv").await?;
    assert!(interior.contains(&"arriveVoice".to_owned()), "{interior:?}");
    assert!(interior.contains(&"rivetVoice".to_owned()), "{interior:?}");
    for query in ["words.Dispatch.planqe", "words.Dispatch.plqeng"] {
        let error = calls(&e, query, OUT, json!({"depth":0}))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("No callable symbol"), "{error}");
    }
    Ok(())
}

#[tokio::test]
async fn bare_pairs_include_word_initials_in_all_four_case_variants() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("FindZX.java"),
        "package pairs; class FindZX {
            void zxStart() {}
            void zoneXtwo() {}
            void readZoneXtwo() {}
            void seezxWithin() {}
        }",
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for key in ["zx", "Zx", "zX", "ZX"] {
        let hits = alternatives(&e, key).await?;
        for name in ["zxStart", "zoneXtwo", "readZoneXtwo", "seezxWithin"] {
            assert!(
                hits.contains(&format!("pairs.FindZX.{name}()")),
                "{key} missing {name} in {hits:?}"
            );
        }
    }
    assert_eq!(
        members(&e, "pairs.FindZX.zx").await?,
        ["seezxWithin", "zxStart"]
    );
    Ok(())
}

#[tokio::test]
async fn rank_consecutive_prefixes_before_initials_and_reject_lowercase_digit_transitions()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Names.java"),
        "package pairs; class Names {
            void zoneXtwo() {}
            void zxStart() {}
            void finishZx() {}
            void readZoneXtwo() {}
            void seezxWithin() {}
            void read2zoo_xray() {}
        }",
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    let local = alternatives(&e, "zx")
        .await?
        .into_iter()
        .filter_map(|item| item.strip_prefix("pairs.Names.").map(str::to_owned))
        .collect::<Vec<_>>();
    assert_eq!(
        local,
        [
            "zxStart()",
            "zoneXtwo()",
            "finishZx()",
            "readZoneXtwo()",
            "seezxWithin()"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn rank_an_intervening_word_and_a_one_letter_prefix_without_changing_membership() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Dispatch.java"),
        "package words; class Dispatch {
            void rivetVisualEntry() {}
            void xRivetVisualEntry() {}
            void deriveEffectiveLevel() {}
            void rivetVoice() {}
            void ribVoice() {}
            void rivet2Voice() {}
            void renderItemVoice() {}
            void makeRivetVoice() {}
            void arriveVoice() {}
        }",
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for (key, order) in [
        (
            "rivee",
            &[
                "rivetVisualEntry()",
                "deriveEffectiveLevel()",
                "xRivetVisualEntry()",
            ][..],
        ),
        (
            "rivo",
            &[
                "ribVoice()",
                "rivetVoice()",
                "rivet2Voice()",
                "renderItemVoice()",
                "makeRivetVoice()",
            ][..],
        ),
    ] {
        let local = alternatives(&e, key)
            .await?
            .into_iter()
            .filter_map(|item| item.strip_prefix("words.Dispatch.").map(str::to_owned))
            .collect::<Vec<_>>();
        assert_eq!(local, order, "{key}");
    }
    Ok(())
}
