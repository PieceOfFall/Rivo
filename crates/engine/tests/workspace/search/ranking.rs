//! Ordering matters when a client asks for a single declaration.
use super::{Catalog, Config, Engine, Result, fs, json};

fn project(groups: &[(&str, &[&str])]) -> Result<Catalog> {
    let dir = tempfile::tempdir()?;
    for (pkg, names) in groups {
        let path = dir.path().join("src").join(pkg);
        fs::create_dir_all(&path)?;
        for name in *names {
            fs::write(
                path.join(format!("{name}.java")),
                format!(
                    "package {pkg};\npublic class {name} {{\n    void tag{name}() {{}}\n    void reset() {{}}\n}}\n"
                ),
            )?;
        }
    }
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    Ok(Catalog { _dir: dir, engine })
}

#[tokio::test]
async fn query_case_and_word_starts_precede_alphabetical_ties() -> Result<()> {
    let app = project(&[(
        "app",
        &[
            "ScopeReader",
            "sessionResponse",
            "systemReader",
            "SampleResult",
            "sampleRecord",
            "XMLSequenceReader",
        ],
    )])?;
    for q in ["sr", "sR", "app.sr"] {
        let (hits, more) = app.query(json!({"q":q,"limit":4})).await?;
        assert!(more);
        assert_eq!(
            hits,
            [
                "app/sampleRecord:2",
                "app/sessionResponse:2",
                "app/systemReader:2",
                "app/SampleResult:2"
            ],
            "{q}"
        );
    }
    for q in ["SR", "Sr"] {
        let (hits, more) = app.query(json!({"q":q,"limit":3})).await?;
        assert!(more);
        assert_eq!(
            hits,
            [
                "app/SampleResult:2",
                "app/ScopeReader:2",
                "app/sampleRecord:2"
            ],
            "{q}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn qualified_members_prefer_the_exact_owner_then_shorter_word_paths() -> Result<()> {
    let app = project(&[(
        "demo",
        &["Store", "AppStore", "Buyer", "BookStore", "MidBookStore"],
    )])?;
    for q in ["Store.reset", "demo.Store.reset", "Store#reset"] {
        let (hits, more) = app.query(json!({"q":q,"limit":2})).await?;
        assert!(more);
        assert_eq!(hits, ["demo/Store:4", "demo/AppStore:4"], "{q}");
    }
    for q in ["demo.reset", "*.reset"] {
        let (hits, more) = app.query(json!({"q":q,"limit":3})).await?;
        assert!(more);
        assert_eq!(
            hits,
            ["demo/Buyer:4", "demo/Store:4", "demo/AppStore:4"],
            "{q}"
        );
    }
    let (hits, more) = app.query(json!({"q":"reset","limit":2})).await?;
    assert!(more);
    assert_eq!(hits, ["demo/AppStore:4", "demo/BookStore:4"]);
    Ok(())
}

#[tokio::test]
async fn embedded_abbreviations_respect_each_capital() -> Result<()> {
    let app = project(&[(
        "app",
        &["User", "UserService", "UserAdmin", "HttpURLService"],
    )])?;
    for q in ["US", "USe"] {
        let (hits, more) = app.query(json!({"q":q})).await?;
        assert!(!more);
        assert_eq!(
            hits,
            [
                "app/UserService:2",
                "app/User:2",
                "app/UserAdmin:2",
                "app/HttpURLService:2",
                "app/HttpURLService:3",
                "app/UserService:3",
                "app/User:3",
                "app/UserAdmin:3"
            ],
            "{q}"
        );
    }
    let (hits, _) = app.query(json!({"q":"us"})).await?;
    assert_eq!(
        hits,
        [
            "app/User:2",
            "app/UserAdmin:2",
            "app/UserService:2",
            "app/HttpURLService:2",
            "app/User:3",
            "app/UserAdmin:3",
            "app/UserService:3",
            "app/HttpURLService:3"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn constants_do_not_shadow_lowercase_fields_in_truncated_word_searches() -> Result<()> {
    let app = project(&[("app", &["Survey"])])?;
    fs::write(
        app._dir.path().join("src/app/Survey.java"),
        "package app;\nclass Survey {\nString USER_TABLE_NAME;\nString displayName;\nString getDisplayName;\nString setDisplayName;\n}\n",
    )?;
    for q in ["name", "*name", "*Name"] {
        let (hits, more) = app.query(json!({"q":q,"limit":3})).await?;
        assert!(more);
        assert_eq!(
            hits,
            ["app/Survey:4", "app/Survey:5", "app/Survey:6"],
            "{q}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn internal_wildcards_do_not_admit_an_abbreviation_starting_inside_an_acronym() -> Result<()>
{
    let app = project(&[(
        "app",
        &["UserService", "UserServiceImpl", "HttpURLService", "User"],
    )])?;
    for q in ["U*Rs", "u*Rs", "URs", "uRs", "*u*RS*"] {
        let (hits, _) = app.query(json!({"q":q})).await?;
        assert!(hits.is_empty(), "{q}: {hits:?}");
    }
    for q in ["u*rs", "*u*rs*", "*U*RS", "U*RS", "*rs", "*RS"] {
        let (hits, more) = app.query(json!({"q":q})).await?;
        assert!(!more);
        assert_eq!(
            hits,
            [
                "app/UserService:2",
                "app/UserServiceImpl:2",
                "app/UserService:3",
                "app/UserServiceImpl:3"
            ],
            "{q}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn direct_words_precede_skipped_words_and_package_only_matches() -> Result<()> {
    let app = project(&[(
        "client",
        &[
            "AccountTest",
            "HttpClient",
            "HttpURLService",
            "RestClient",
            "UserService",
            "User",
        ],
    )])?;
    for (q, expected) in [
        ("*Cl*t", ["client/HttpClient:3", "client/RestClient:3"]),
        ("tUS", ["client/UserService:3", "client/HttpURLService:3"]),
        ("tagU", ["client/User:3", "client/UserService:3"]),
    ] {
        let (hits, more) = app.query(json!({"q":q,"limit":2})).await?;
        assert!(more);
        assert_eq!(hits, expected, "{q}");
    }
    Ok(())
}

#[tokio::test]
async fn every_scope_and_limit_returns_a_prefix_of_the_full_order() -> Result<()> {
    let app = project(&[(
        "demo",
        &[
            "Store",
            "BookStore",
            "AppStore",
            "Buyer",
            "BuyerService",
            "Calendar",
            "Callback",
            "CartManager",
            "MidBookStore",
            "Purchases",
            "UppercaseHTTPStore",
            "Xs",
        ],
    )])?;
    for q in [
        "demo.r",
        "D.r",
        "Store.reset",
        "Store.res",
        "*re*",
        "reset",
        "*",
        "*.reset",
    ] {
        let (all, more) = app.query(json!({"q":q})).await?;
        assert!(!more);
        assert!(all.len() >= 5, "{q} {all:?}");
        if q.ends_with(".r") {
            assert_eq!(
                &all[..3],
                ["demo/Buyer:4", "demo/BuyerService:4", "demo/Calendar:4"]
            );
        } else if q == "Store.res" {
            assert_eq!(
                &all[..3],
                ["demo/AppStore:4", "demo/BookStore:4", "demo/MidBookStore:4"]
            );
        }
        for limit in [1, 2, 3, 5, all.len(), all.len() + 1] {
            let (hits, more) = app
                .query(json!({"q":q,"limit":limit,"paths":["src/demo/"]}))
                .await?;
            assert_eq!(hits, &all[..limit.min(all.len())], "{q} {limit}");
            assert_eq!(more, limit <= all.len(), "{q} {limit}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn numbered_symbols_do_not_reuse_a_digit_or_a_capital_at_a_word_boundary() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/navigation/ordering/Routes.java"
    ));
    fs::write(dir.path().join("Routes.java"), source)?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    let app = Catalog { _dir: dir, engine };
    for (query, names) in [
        ("Target11", &["Target11", "Target112"][..]),
        (
            "Target2",
            &[
                "Target2",
                "Target20",
                "Target23",
                "Target02",
                "Target12",
                "TargetX2",
                "Target121",
                "Target112",
            ],
        ),
        ("Target12", &["Target12", "Target121"]),
        ("Target111", &[]),
        ("TargetCac", &["TargetCache"]),
        ("fetchBEE", &["fetchBeeEntry"]),
        ("fetchCC", &["fetchCallCountEntry"]),
        (
            "fetch1E",
            &[
                "fetch1Entry",
                "fetch10Entry",
                "fetch11Entry",
                "fetch12Entry",
                "fetch101Entry",
                "fetch112Entry",
                "fetch121Entry",
            ],
        ),
    ] {
        let (hits, more) = app.query(json!({"q":query})).await?;
        let expected = names
            .iter()
            .map(|n| {
                let line = source
                    .lines()
                    .position(|s| {
                        s.contains(&format!("class {n} ")) || s.contains(&format!("void {n}("))
                    })
                    .unwrap();
                format!("Routes:{}", line + 1)
            })
            .collect::<Vec<_>>();
        assert!(!more, "{query}");
        assert_eq!(hits, expected, "{query}");
    }
    Ok(())
}
