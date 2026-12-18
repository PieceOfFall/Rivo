//! Public Java 8 search contracts with deliberate near misses.
use anyhow::{Context, Result};
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

struct Catalog {
    _dir: tempfile::TempDir,
    engine: Arc<Engine>,
}
impl Catalog {
    fn new(enhanced: bool) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        for (package, names) in [
            (
                "left",
                &[
                    "HttpClient",
                    "User",
                    "UserService",
                    "AccountTest",
                    "Hi",
                    "Logger",
                    "OrderManager",
                ][..],
            ),
            (
                "right",
                &[
                    "HttpClient",
                    "XmlRequestBody",
                    "HttpConnection",
                    "JsonCodec",
                    "ResultSet",
                ][..],
            ),
            (
                "demo",
                &["SimpleHttpClient", "AuditRecord", "BuildController"][..],
            ),
        ] {
            let path = dir.path().join("src").join(package);
            fs::create_dir_all(&path)?;
            for name in names {
                fs::write(
                    path.join(format!("{name}.java")),
                    format!(
                        "package {package};\npublic class {name} {{\n    public void tag{name}() {{}}\n}}\n"
                    ),
                )?;
            }
        }
        let engine = Engine::new(
            &[dir.path().to_owned()],
            Config {
                enhanced,
                ..Default::default()
            },
        )?;
        Ok(Self { _dir: dir, engine })
    }
    async fn query(&self, args: Value) -> Result<(Vec<String>, bool)> {
        let out = self
            .engine
            .call("search_symbol", args, Default::default())
            .await?;
        let items = out["items"].as_array().context("Expected search results")?;
        let rows = items
            .iter()
            .map(|v| {
                let name = v["filePath"]
                    .as_str()
                    .unwrap()
                    .trim_start_matches("src/")
                    .trim_end_matches(".java");
                format!("{name}:{}", v["startLine"])
            })
            .collect();
        Ok((rows, out["more"] == true))
    }
}

#[tokio::test]
async fn search_matches_name_boundaries_globs_and_qualified_owner_segments() -> Result<()> {
    for enhanced in [false, true] {
        let app = Catalog::new(enhanced)?;
        for q in ["HCli", "htcl", "Http Cli", "*Client", "HttpC*ie", "hCl"] {
            let (mut hits, more) = app.query(json!({"q":q})).await?;
            assert!(!more);
            assert_eq!(
                hits.first().map(String::as_str),
                Some("left/HttpClient:2"),
                "{q} {hits:?}"
            );
            hits.sort();
            assert_eq!(
                hits,
                [
                    "demo/SimpleHttpClient:2",
                    "demo/SimpleHttpClient:3",
                    "left/HttpClient:2",
                    "left/HttpClient:3",
                    "right/HttpClient:2",
                    "right/HttpClient:3"
                ],
                "{q}"
            );
        }
        for q in ["hpCl", "UxrS", "UsrS", "Grtg", "Hx*Cli"] {
            let (hits, _) = app.query(json!({"q":q})).await?;
            assert!(hits.is_empty(), "{q} {hits:?}");
        }
        for q in ["right.HttpClient.tag", "ri.HCli.tHC", "r.HC.tagHttpCl"] {
            let (hits, _) = app.query(json!({"q":q})).await?;
            assert_eq!(hits, ["right/HttpClient:3"], "{q}");
        }
        let (hits, more) = app
            .query(json!({"q":"US","paths":["src/left/"],"limit":2}))
            .await?;
        assert!(more);
        assert_eq!(hits, ["left/UserService:2", "left/User:2"]);
        let (hits, more) = app
            .query(json!({"q":"us","paths":["src/left/"],"limit":2}))
            .await?;
        assert!(more);
        assert_eq!(hits, ["left/User:2", "left/UserService:2"]);
        let (hits, more) = app.query(json!({"q":"XRBo","limit":1})).await?;
        assert!(more);
        assert_eq!(hits, ["right/XmlRequestBody:2"]);
    }
    Ok(())
}

#[tokio::test]
async fn short_abbreviations_cannot_jump_from_the_middle_of_a_word() -> Result<()> {
    let app = Catalog::new(false)?;
    for q in ["ttcl", "XRBx", "xs", "TtP"] {
        let (hits, _) = app
            .query(json!({"q":q,"paths":["src/left/HttpClient.java"]}))
            .await?;
        assert!(hits.is_empty(), "{q} {hits:?}");
    }
    let (hits, _) = app
        .query(json!({"q":"TC","paths":["src/left/HttpClient.java"]}))
        .await?;
    // tagHttpClient has a word starting with t. HttpClient only has t in its middle.
    assert_eq!(hits, ["left/HttpClient:3"]);
    for q in ["HC", "htc", "tpcl", "ttp", "TTP", "HttpClient#tHC"] {
        let (hits, _) = app
            .query(json!({"q":q,"paths":["src/left/HttpClient.java"]}))
            .await?;
        assert!(!hits.is_empty(), "{q}");
    }
    Ok(())
}

#[tokio::test]
async fn strict_file_search_applies_filename_order_before_limit_and_enhanced_keeps_lexical_paths()
-> Result<()> {
    for enhanced in [false, true] {
        let dir = tempfile::tempdir()?;
        for name in ["Formatter.java", "Greeting.java", "Caller.java"] {
            fs::write(dir.path().join(name), "")?;
        }
        let app = Engine::new(
            &[dir.path().to_owned()],
            Config {
                enhanced,
                ..Default::default()
            },
        )?;
        let result = app
            .call(
                "search_file",
                json!({"q":"*.java","limit":2}),
                Default::default(),
            )
            .await?;
        let items = result["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(result["more"], true);
        let case_sensitive = rivo_core::Project::open(dir.path())?.case_sensitive();
        let expected = if enhanced {
            ["Caller.java", "Formatter.java"]
        } else if case_sensitive {
            ["Formatter.java", "Caller.java"]
        } else {
            // IDEA RefreshWorker.adjustCaseSensitivity fastutil descending order.
            ["Greeting.java", "Formatter.java"]
        };
        assert_eq!(items[0]["filePath"], expected[0]);
        assert_eq!(items[1]["filePath"], expected[1]);
    }
    Ok(())
}

#[tokio::test]
async fn only_unqualified_strict_search_collapses_overrides_and_keeps_unrelated_overloads()
-> Result<()> {
    for enhanced in [false, true] {
        let dir = tempfile::tempdir()?;
        for (file, body) in [
            (
                "Catalog",
                "public interface Catalog { String findUser(String n); }",
            ),
            (
                "UserCatalog",
                "public class UserCatalog implements Catalog { public String findUser(String n){return n;} public String findUser(long n){return \"\";} }",
            ),
            (
                "AdminCatalog",
                "public class AdminCatalog extends UserCatalog { public String findUser(String n){return n;} public String findUser(long n,boolean b){return \"\";} }",
            ),
            (
                "Service",
                "public class Service { public String findUser(String n){return n;} }",
            ),
        ] {
            fs::write(
                dir.path().join(format!("{file}.java")),
                format!("package app;\n{body}\n"),
            )?;
        }
        let app = Engine::new(
            &[dir.path().to_owned()],
            Config {
                enhanced,
                ..Default::default()
            },
        )?;
        for (q, expected) in [
            ("findUser", if enhanced { 6 } else { 4 }),
            ("fU", if enhanced { 6 } else { 4 }),
            ("Catalog.findUser", 5),
            ("AdminCatalog.findUser", 2),
            ("UserCatalog.findUser", 2),
            ("app.findUser", 6),
        ] {
            let result = app
                .call("search_symbol", json!({"q":q}), Default::default())
                .await?;
            assert_eq!(
                result["items"].as_array().unwrap().len(),
                expected,
                "{q} {result}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn scoped_overrides_and_mixed_alphabet_names_are_discoverable() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (file, body) in [
        ("Catalog", "interface Catalog {void run();}"),
        (
            "UserService",
            "class UserService implements Catalog {\n public void run() {}\n static final int USER_TABLE_NAME = 8;\n}",
        ),
        (
            "UserServiceImpl",
            "class UserServiceImpl extends UserService {}",
        ),
        ("用户服务", "class 用户服务 {}"),
        ("Order_Entry", "class Order_Entry {}"),
    ] {
        fs::write(
            dir.path().join(format!("{file}.java")),
            format!("package app;\n{body}\n"),
        )?;
    }
    let app = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for (input, path) in [
        (
            json!({"q":"run","paths":["UserService.java"]}),
            "UserService.java",
        ),
        (json!({"q":"UTN"}), "UserService.java"),
        (json!({"q":"u_t_n"}), "UserService.java"),
        (json!({"q":"O_E"}), "Order_Entry.java"),
        (json!({"q":"用服"}), "用户服务.java"),
        (json!({"q":"用户 服务"}), "用户服务.java"),
        (json!({"q":"UserService "}), "UserService.java"),
    ] {
        let result = app
            .call("search_symbol", input.clone(), Default::default())
            .await?;
        assert_eq!(
            result["items"].as_array().unwrap().len(),
            1,
            "{input} {result}"
        );
        assert_eq!(result["items"][0]["filePath"], path, "{input}");
    }
    Ok(())
}

#[tokio::test]
async fn wildcard_can_cross_owner_boundaries_but_cannot_start_an_acronym_inside_a_word()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    for (name, method) in [
        ("HttpClient", "sendRequest"),
        ("HttpURLService", "tagHttpURLService"),
        ("UserService", "parseUTF8Input"),
        ("Owner", "getHTTPStatus"),
    ] {
        fs::write(
            dir.path().join(format!("{name}.java")),
            format!("package app;\npublic class {name} {{\npublic void {method}() {{}}\n}}\n"),
        )?;
    }
    let app = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for (q, expected) in [
        ("*Cl*en", vec!["HttpClient:2", "HttpClient:3"]),
        ("User*parse", vec!["UserService:3"]),
        ("u*rs", vec!["UserService:2", "UserService:3"]),
        ("gHS", vec!["Owner:3"]),
        ("gHtS", vec!["HttpURLService:3", "Owner:3"]),
    ] {
        let result = app
            .call("search_symbol", json!({"q":q}), Default::default())
            .await?;
        let mut hits = result["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                format!(
                    "{}:{}",
                    e["filePath"].as_str().unwrap().trim_end_matches(".java"),
                    e["startLine"]
                )
            })
            .collect::<Vec<_>>();
        hits.sort();
        assert_eq!(hits, expected, "{q}");
    }
    Ok(())
}

mod models;
mod multilingual;
mod ranges;
mod ranking;

#[tokio::test]
async fn small_search_limits_are_stable_prefixes_after_ranking_and_path_filtering() -> Result<()> {
    for enhanced in [false, true] {
        let app = Catalog::new(enhanced)?;
        for q in ["*", "*Client", "HCli", "tag", "us", "Http", "missing"] {
            for paths in [json!([]), json!(["src/left", "src/demo"])] {
                let (all, more) = app.query(json!({"q":q,"paths":paths})).await?;
                assert!(!more);
                for limit in [1, 2, 3, 5, 11, 32] {
                    let (rows, more) = app
                        .query(json!({"q":q,"paths":paths,"limit":limit}))
                        .await?;
                    // The strict consumer stops as soon as it fills a page.
                    let expected_more = if enhanced {
                        all.len() > limit
                    } else {
                        all.len() >= limit
                    };
                    assert_eq!(more, expected_more, "{q} {limit} {paths}");
                    assert_eq!(rows, all[..all.len().min(limit)], "{q} {limit} {paths}");
                }
            }
        }
    }
    Ok(())
}
