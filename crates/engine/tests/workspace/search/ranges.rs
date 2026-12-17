//! The reference uses a full PSI element range. Editing and binding still
//! use the unextended token extent, including for comma-separated fields.
use super::{Config, Engine, Result, fs, json};

const SOURCE: &str = r#"package spans;

// note One.
class Beacon {
    // 🧭 Plain
    // second
    int beaconAlpha = 3, beaconBeta, beaconGamma = 5; // tail

    /* Block */
    int beaconFourth;

    /* blank */

    int beaconBlank;

    /** for var */

    int beaconDoc;

    int beaconPrev; // above
    int beaconNext;

    // mixed
    /* other */
    // last
    int beaconMixed;

    /// line
    /// line2
    public void beaconMarkdown() {} // closing

    /** Javadoc */
    // before
    @Deprecated
    public void beaconBefore() {}

    // start
    /** Javadoc */
    void beaconStart() {}

    /* attached */ int beaconSide;
    int beaconOne; /* inline */ int beaconTwo;

    // blank 1

    // blank 2
    int beaconBlankTwo;

    // ---
    // -----
    int beaconLines;

    // line
    @Deprecated int beaconAttr;
    int beaconArray[], /* 1 */ beaconVal = 1,
    // next
    beaconName;

    void beaconTrailing() {} /* after */
    // leader
    class BeaconInner {}
    /** For n */
    int beaconFiled1 /* middle */, beaconFile2 /*end*/ ;
}
"#;

#[tokio::test]
async fn java8_member_ranges_include_bound_comments_and_split_field_declarators() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Beacon.java"), SOURCE)?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    let result = e
        .call("search_symbol", json!({"q":"Beacon"}), Default::default())
        .await?;
    let mut spans = result["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["startLine"].as_u64().unwrap(),
                p["startColumn"].as_u64().unwrap(),
                p["endLine"].as_u64().unwrap(),
                p["endColumn"].as_u64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    spans.sort_unstable();
    assert_eq!(
        spans,
        [
            (3, 1, 64, 2),
            (5, 5, 7, 24),
            (7, 26, 7, 36),
            (7, 38, 7, 62),
            (9, 5, 10, 22),
            (14, 5, 14, 21),
            (16, 5, 18, 19),
            (20, 5, 20, 29),
            (21, 5, 21, 20),
            (23, 5, 26, 21),
            (28, 5, 30, 47),
            (32, 5, 35, 34),
            (38, 5, 39, 26),
            (41, 5, 41, 35),
            (42, 5, 42, 32),
            (42, 33, 42, 47),
            (46, 5, 47, 24),
            (49, 5, 51, 21),
            (53, 5, 54, 32),
            (55, 5, 55, 22),
            (55, 32, 55, 45),
            (56, 5, 57, 16),
            (59, 5, 59, 41),
            (60, 5, 61, 25),
            (62, 5, 63, 34),
            (63, 36, 63, 57)
        ]
    );
    Ok(())
}
