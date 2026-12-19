//! Public warning positions from Java 8 and 17. Each fixture includes
//! negative controls at adjacent declarations.
use super::{Result, at, findings_at_level};

const DETECTOR: &str = "SafeVarargsDetector";
const SAFE: &str = "SafeVarargsOnNonReifiableType";

#[tokio::test]
async fn component_types_and_parameter_writes_decide_heap_pollution() -> Result<()> {
    let code = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/declarations/Spread.java"
    ));
    let rows = findings_at_level("Spread", code, "JDK_17").await?;
    assert_eq!(
        at(&rows, DETECTOR),
        [
            (6, 28),
            (7, 17),
            (10, 17),
            (12, 17),
            (13, 18),
            (16, 17),
            (17, 17),
            (22, 46),
            (23, 58),
            (25, 8),
            (26, 38)
        ]
    );
    assert_eq!(at(&rows, SAFE), [(18, 49), (19, 46)]);
    assert!(
        rows.iter()
            .filter(|d| d["inspectionId"] == DETECTOR)
            .all(
                |d| d["description"] == "Possible heap pollution from parameterized vararg type"
                    && d["severity"] == "WARNING"
            )
    );
    Ok(())
}

#[tokio::test]
async fn canonical_constructors_and_language_levels_have_independent_anchors() -> Result<()> {
    let code = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/declarations/Complex.java"
    ));
    let rows = findings_at_level("Complex", code, "JDK_17").await?;
    assert_eq!(
        at(&rows, DETECTOR),
        [
            (4, 21),
            (6, 17),
            (8, 10),
            (9, 17),
            (13, 5),
            (17, 44),
            (18, 44),
            (19, 8),
            (20, 8)
        ]
    );
    assert_eq!(at(&rows, SAFE), [(11, 41), (14, 68)]);
    let java8 = code.split_once("record RecordOne").unwrap().0;
    let rows = findings_at_level("Complex", java8, "JDK_1_8").await?;
    assert_eq!(
        at(&rows, DETECTOR),
        [(4, 21), (6, 17), (8, 10), (9, 17), (13, 5)]
    );
    assert_eq!(at(&rows, SAFE), [(14, 68)]);
    Ok(())
}

#[tokio::test]
async fn reifiability_tracks_enclosing_types_and_lexical_bindings() -> Result<()> {
    let code = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/declarations/Bounds.java"
    ));
    let rows = findings_at_level("Bounds", code, "JDK_17").await?;
    assert_eq!(
        at(&rows, DETECTOR),
        [(7, 10), (12, 17), (16, 17), (17, 17), (19, 28), (20, 27)]
    );
    let masked = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/declarations/Derived.java"
    ));
    let rows = findings_at_level("Derived", masked, "JDK_17").await?;
    assert_eq!(at(&rows, DETECTOR), [(35, 37)]);
    assert!(at(&rows, SAFE).is_empty());
    Ok(())
}
