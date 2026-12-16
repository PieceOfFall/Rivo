//! Qualified hierarchy search treats lowercase runs as literal fragments.
use super::{Arc, Config, Engine, OUT, Result, alternatives, calls, fs, json};

fn fixture() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Catalog.java"),
        r#"package names;
class Catalog {
    void getNoClientCode() {}
    void getNoClient() {}
    void openCartLater() {}
    void octetLength() {}
    void octet2long() {}
    void octet2Long() {}
    void octet_long() {}
    void onClose() {}
    void authLineBar() {}
    void setDefaultBinding() {}
    void faultBean() {}
    void formatFAULT_NOT_BOUND() {}
    void updateGUIDName() {}
    void getId() {}
    void readID() {}
    void getlabel() {}
    void getLabel() {}
}
class Label {
    Label() {}
    void relabel() {}
    void changeLabel() {}
    void outputlabelText() {}
}
"#,
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    Ok((dir, e))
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
async fn lowercase_segments_do_not_skip_words_or_jump_across_digits() -> Result<()> {
    let (_root, e) = fixture()?;
    assert_eq!(
        members(&e, "names.Catalog.ocl").await?,
        ["getNoClient", "getNoClientCode"]
    );
    assert_eq!(
        members(&e, "names.Catalog.ocL").await?,
        [
            "getNoClient",
            "getNoClientCode",
            "octet2Long",
            "octetLength",
            "octet_long"
        ]
    );
    assert_eq!(
        members(&e, "names.Catalog.oCL").await?,
        [
            "getNoClient",
            "getNoClientCode",
            "octet2Long",
            "octetLength",
            "octet_long",
            "onClose",
            "openCartLater"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn upper_case_runs_and_substrings_can_continue_at_an_initial() -> Result<()> {
    let (_root, e) = fixture()?;
    assert_eq!(
        members(&e, "names.Catalog.Id").await?,
        ["getId", "readID", "updateGUIDName"]
    );
    assert_eq!(
        members(&e, "names.Catalog.auLB").await?,
        [
            "authLineBar",
            "faultBean",
            "formatFAULT_NOT_BOUND",
            "setDefaultBinding"
        ]
    );
    for q in ["AuLB", "AULB"] {
        assert_eq!(
            members(&e, &format!("names.Catalog.{q}")).await?,
            ["authLineBar", "formatFAULT_NOT_BOUND"],
            "{q}"
        );
    }
    assert_eq!(
        members(&e, "names.Catalog.aulB").await?,
        ["faultBean", "formatFAULT_NOT_BOUND", "setDefaultBinding"]
    );
    Ok(())
}

#[tokio::test]
async fn matching_type_names_allow_internal_fragments_only_inside_the_qualified_owner() -> Result<()>
{
    let (_root, e) = fixture()?;
    assert_eq!(
        members(&e, "names.Label").await?,
        ["changeLabel", "getLabel", "outputlabelText", "relabel"]
    );
    let exact = calls(&e, "names.Catalog.Label", OUT, json!({"depth":0})).await?;
    assert!(exact.contains("getLabel()"), "{exact}");
    Ok(())
}

#[tokio::test]
async fn generated_nested_sdk_constructors_are_not_fuzzy_type_candidates() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    if !home.join("jre/lib/rt.jar").is_file() || !home.join("src.zip").is_file() {
        return Ok(());
    }
    let (_root, e) = fixture()?;
    for query in ["java.util.Formatter.Date", "java.util.Formatter.DateTime"] {
        let choices = alternatives(&e, query).await?;
        assert_eq!(choices.len(), 2, "{choices:?}");
        assert!(
            choices
                .iter()
                .all(|s| !s.starts_with("java.util.Formatter.DateTime(")),
            "{choices:?}"
        );
    }
    for q in [
        "java.util.Formatter.DateTime()",
        "java.util.Formatter.DateTime.DateTime",
        "java.util.Formatter.DateTime.DateTime()",
    ] {
        let tree = calls(&e, q, OUT, json!({"depth":0})).await?;
        assert!(tree.contains("rt.jar!/java/util/Formatter.class"), "{tree}");
    }
    let options = alternatives(&e, "java.lang.String").await?;
    for q in [
        "java.lang.String.substring(int)",
        "java.lang.StringBuffer.substring(int, int)",
        "java.lang.AbstractStringBuilder.substring(int)",
    ] {
        assert!(options.iter().any(|s| s == q), "{q}");
    }
    Ok(())
}

#[tokio::test]
async fn only_contiguous_fragments_can_start_inside_an_acronym() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Dictionary.java"),
        r#"package initials;
class Dictionary {
    void getOMClient() {}
    void getOClass() {}
    void getDOMClass() {}
    void getDOMEClient() {}
    void PROCESS_LINE() {}
    void getXMLLabel() {}
    void getXMLabel() {}
    void getGUIDName() {}
    void getIDName() {}
}
"#,
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for q in ["oCL", "OCL", "oCl"] {
        assert_eq!(
            members(&e, &format!("initials.Dictionary.{q}")).await?,
            ["getOClass", "getOMClient"],
            "{q}"
        );
    }
    for q in ["Id", "iDN", "IDN"] {
        assert_eq!(
            members(&e, &format!("initials.Dictionary.{q}")).await?,
            ["getGUIDName", "getIDName"],
            "{q}"
        );
    }
    let unique = calls(&e, "initials.Dictionary.xMLL", OUT, json!({"depth":0})).await?;
    assert!(unique.contains("getXMLLabel()"), "{unique}");
    Ok(())
}

#[tokio::test]
async fn annotation_elements_belong_to_their_annotation_interface() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Tag.java"),
        "package tags; @interface Tag { String marker(); String markerName(); }",
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    let message = calls(&e, "tags.Tag.mark", OUT, json!({"depth":0}))
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(
        message.matches("of interface tags.Tag (").count(),
        2,
        "{message}"
    );
    Ok(())
}
