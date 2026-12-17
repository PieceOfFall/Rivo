//! Target selection is distinct from resolving an invocation in a source file.
mod archives;
mod constructors;
mod contributors;
mod descendants;
mod fragments;
mod ordering;
mod sdk;
mod secondary;
mod types;
mod window;
mod words;
use super::{Arc, Config, Engine, IN, OUT, Result, calls, fs, json};

fn project() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Store.java"),
        include_str!("../../../../../tests/fixtures/jvm/Store.java"),
    )?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    Ok((dir, e))
}

async fn alternatives(e: &Arc<Engine>, name: &str) -> Result<Vec<String>> {
    let message = calls(e, name, OUT, json!({"depth":0,"timeout":60000}))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        message.starts_with("Ambiguous symbolFqn"),
        "{name}: {message}"
    );
    Ok(message
        .lines()
        .filter_map(|line| line.strip_prefix("  symbolFqn: ").map(String::from))
        .collect())
}

async fn members(e: &Arc<Engine>, query: &str) -> Result<Vec<String>> {
    let mut names = alternatives(e, query)
        .await?
        .into_iter()
        .map(|s| {
            s.rsplit('.')
                .next()
                .unwrap()
                .trim_end_matches("()")
                .to_owned()
        })
        .collect::<Vec<_>>();
    names.sort();
    Ok(names)
}

#[tokio::test]
async fn matching_signatures_win_before_qualified_and_partial_method_search() -> Result<()> {
    let (dir, e) = project()?;
    let exact = [
        "dispatch.Store.loadCart(String)",
        "dispatch.Store.loadCart(int)",
    ];
    assert_eq!(alternatives(&e, "dispatch.Store.loadCart").await?, exact);
    for q in [
        "dispatch.Store.loadCart(java.lang.String)",
        "Store.loadCart(String)",
        "loadCart(String)",
    ] {
        let root = calls(&e, q, OUT, json!({"depth":0})).await?;
        assert!(root.starts_with("└─ + loadCart(String)"), "{q}: {root}");
    }
    let remote = "dispatch.RemoteStore.loadCart()";
    let service = "dispatch.StoreService.loadCart()";
    let after = "dispatch.Store.loadCartLater()";
    let reload = "dispatch.RemoteStore.reloadCart()";
    let methods = [exact[0], exact[1], remote, service, after, reload];
    let unqualified = [remote, exact[0], exact[1], service, after, reload];
    assert_eq!(alternatives(&e, "loadCart").await?, unqualified[..4]);
    assert_eq!(
        alternatives(&e, "loadCart(java.lang.String)").await?,
        unqualified
    );
    for q in ["dispatch.Store.loadCart(boolean)", "dispatch.loadCart"] {
        assert_eq!(alternatives(&e, q).await?, methods, "{q}");
    }
    assert_eq!(
        alternatives(&e, "dispatch.Sto.loadCart(int)").await?,
        [exact[0], exact[1], service, remote, after, reload]
    );
    assert_eq!(
        alternatives(&e, "dispatch.Store.LOADCART").await?,
        methods[..5]
    );
    let strict = calls(&e, "dispatch.Store", OUT, json!({"depth":0})).await?;
    assert!(strict.starts_with("└─ + StoreService()"), "{strict}");
    let enhanced = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let explicit = calls(&enhanced, "dispatch.Store", OUT, json!({"depth":0})).await?;
    assert!(explicit.starts_with("└─ + Store()"), "{explicit}");
    assert!(
        calls(&enhanced, "dispatch.Sto.loadCart(int)", OUT, json!({}))
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn unique_partial_targets_keep_their_real_outgoing_and_incoming_scope() -> Result<()> {
    let (_dir, e) = project()?;
    for (direction, symbol) in [
        (IN, "dispatch.StoreService.open()"),
        (OUT, "dispatch.Store.loadCart(int)"),
    ] {
        let tree = calls(&e, "dispatch.Store.clo", direction, json!({"depth":1})).await?;
        assert!(
            tree.starts_with("└─ + closeCart()") && tree.contains(symbol),
            "{tree}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn short_owner_collisions_include_nested_types_before_selecting_a_root() -> Result<()> {
    let (dir, e) = project()?;
    for (first, second) in [("Store", "RemoteStore"), ("RemoteStore", "Store")] {
        let name = format!("dispatch.{first}.Item.itemCode()");
        assert_eq!(
            alternatives(&e, &name).await?,
            [name, format!("dispatch.{second}.Item.itemCode()")]
        );
    }
    let enhanced = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let exact = calls(
        &enhanced,
        "dispatch.RemoteStore.Item.itemCode()",
        OUT,
        json!({"depth":0}),
    )
    .await?;
    assert!(exact.contains("itemCode()"), "{exact}");
    Ok(())
}

#[tokio::test]
async fn identical_display_types_do_not_merge_distinct_date_overloads() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Dates.java"),
        r#"package model;
import java.util.Date;
class Dates {
    String format(Date date) { return forTime(); }
    String format(java.sql.Date day) { return forDay(); }
    String format(Date date, String name) { return name; }
    String forTime() { return "time"; }
    String forDay() { return "day"; }
}"#,
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    let one = "model.Dates.format(Date)";
    let two = "model.Dates.format(Date, String)";
    assert_eq!(alternatives(&e, one).await?, [one, one]);
    for name in [
        "model.Dates.format",
        "model.Dates.format(Date,String)",
        "model.Dates.format(java.util.Date, String)",
    ] {
        assert_eq!(alternatives(&e, name).await?, [one, one, two]);
    }
    for (ty, yes, no) in [
        ("java.util.Date", "forTime", "forDay"),
        ("java.sql.Date", "forDay", "forTime"),
    ] {
        let tree = calls(
            &e,
            &format!("model.Dates#format({ty})"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        assert!(tree.contains(yes) && !tree.contains(no), "{tree}");
    }
    Ok(())
}

#[tokio::test]
async fn lowercase_pairs_require_contiguous_letters_in_method_names() -> Result<()> {
    let (_dir, e) = project()?;
    let message = calls(&e, "dispatch.Store.lc", OUT, json!({"depth":0}))
        .await
        .unwrap_err()
        .to_string();
    assert!(message.starts_with("No callable symbol found"), "{message}");
    for query in ["dispatch.Store.lC", "dispatch.Store.lo"] {
        let candidates = alternatives(&e, query).await?;
        assert!(
            candidates
                .iter()
                .any(|s| s == "dispatch.Store.loadCart(String)"),
            "{query}: {candidates:?}"
        );
    }
    Ok(())
}
