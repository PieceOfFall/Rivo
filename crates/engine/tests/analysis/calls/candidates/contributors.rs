//! Both providers retain the same names as search_symbol. Only the call
//! hierarchy asks a language provider to map an item to a callable root.
use super::{Config, Engine, OUT, Result, alternatives, calls, fs, json};

#[tokio::test]
async fn wildcard_hashes_are_separate_for_fields_methods_and_light_constructors() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Host.java"),
        include_str!("../../../../../../tests/fixtures/navigation/reference/hash/Host.java"),
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for q in ["VectorPlane0*Z", "VectorPlane2*Z"] {
        let message = calls(&e, q, OUT, json!({"depth":0}))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            message.starts_with("No callable symbol found"),
            "{q} {message}"
        );
    }
    for (query, method) in [
        ("VectorPlane1*Z", "VectorPlane1Zip"),
        ("VectorPlane3*Z", "VectorPlane3Zip"),
        ("@VectorPlane3Zip", "VectorPlane3Zip"),
        ("hash.Host1#VectorPlane1*Z", "VectorPlane1Zip"),
        ("hash.Host1.VectorPlane1*Z", "VectorPlane1Zip"),
    ] {
        let out = calls(&e, query, OUT, json!({"depth":0})).await?;
        assert_eq!(
            out,
            format!("└─ + {method}() [filePath=\"Host.java\", treePath=[]]"),
            "{query}"
        );
    }
    assert_eq!(
        alternatives(&e, "VectorPlane*Z").await?,
        [
            "hash.VectorPlane3Zip()",
            "hash.VectorPlane4Zip()",
            "hash.Host1.VectorPlane1Zip()",
            "hash.Host4.VectorPlane4Zip()"
        ]
    );
    assert_eq!(alternatives(&e, "VectorPlane*Zi").await?.len(), 10);
    Ok(())
}

#[tokio::test]
async fn complete_name_still_searches_for_light_constructors_and_methods() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Host.java"),
        include_str!("../../../../../../tests/fixtures/navigation/reference/hash/Host.java"),
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    assert_eq!(
        alternatives(&e, "VectorPlane3Zip").await?,
        ["hash.VectorPlane3Zip()", "hash.Host3.VectorPlane3Zip()"]
    );
    Ok(())
}

#[tokio::test]
async fn short_lookup_can_supply_locals_without_a_qualified_name() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("WidgetManager.java"),
        include_str!(
            "../../../../../../tests/fixtures/navigation/reference/nesting/WidgetManager.java"
        ),
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for q in ["LumenWorker.linkWorker", "LumenWorker.linkWorker()"] {
        let out = calls(&e, q, OUT, json!({"depth":0})).await?;
        assert_eq!(
            out,
            "└─ + linkWorker() [filePath=\"WidgetManager.java\", treePath=[]]"
        );
    }
    let message = calls(&e, "linkWorker", OUT, json!({"depth":0}))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        message.contains(
            "- linkWorker(): String (linkWorker())\n  symbolFqn: LumenWorker.linkWorker()"
        ),
        "{message}"
    );
    assert_eq!(
        alternatives(&e, "linkWorker").await?,
        [
            "anonymous LocalContract.linkWorker()",
            "LumenWorker.linkWorker()",
            "nesting.ModeFlag.linkWorker()",
            "nesting.WidgetManager.Emitter.linkWorker()"
        ],
    );
    Ok(())
}

#[tokio::test]
async fn override_annotation_alone_does_not_hide_a_method() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Adapter.java"),
        "package labels; class Adapter { @Override void performTestAction() {} } class Independent { void performTestAction() {} }",
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    let mut owners = alternatives(&e, "performTestAction").await?;
    owners.sort();
    assert_eq!(
        owners,
        [
            "labels.Adapter.performTestAction()",
            "labels.Independent.performTestAction()"
        ]
    );
    Ok(())
}
