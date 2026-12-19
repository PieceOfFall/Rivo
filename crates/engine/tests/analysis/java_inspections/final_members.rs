//! Member visitors are independent. A modifier can be the anchor of several warnings.
use super::{Result, at, findings_at_level};

#[tokio::test]
async fn final_owners_use_the_psi_member_kind_and_super_signature() -> Result<()> {
    let code = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/declarations/Frozen.java"
    ));
    let rows = findings_at_level("Frozen", code, "JDK_17").await?;
    assert_eq!(
        at(&rows, "ProtectedMemberInFinalClass"),
        [
            (8, 5),
            (8, 5),
            (9, 5),
            (10, 5),
            (11, 5),
            (12, 5),
            (13, 5),
            (17, 5),
            (36, 46),
            (37, 55)
        ]
    );
    assert_eq!(
        at(&rows, "FinalMethodInFinalClass"),
        [
            (16, 25),
            (17, 15),
            (18, 12),
            (19, 13),
            (20, 19),
            (21, 20),
            (28, 53),
            (37, 30)
        ]
    );
    assert_eq!(
        at(&rows, "FinalPrivateMethod"),
        [(19, 13), (21, 20), (32, 13), (34, 20)]
    );
    assert_eq!(
        at(&rows, "FinalStaticMethod"),
        [(20, 19), (21, 20), (34, 20)]
    );
    Ok(())
}

#[tokio::test]
async fn hiding_and_overriding_depend_on_resolution_not_annotation_text() -> Result<()> {
    let code = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/declarations/Derived.java"
    ));
    for (level, private) in [
        ("JDK_1_8", vec![(35, 26)]),
        ("JDK_17", vec![(18, 26), (19, 33), (35, 26)]),
    ] {
        let rows = findings_at_level("Derived", code, level).await?;
        assert_eq!(
            at(&rows, "ProtectedMemberInFinalClass"),
            [(13, 5), (14, 5), (17, 5), (20, 25)]
        );
        assert_eq!(at(&rows, "FinalMethodInFinalClass"), [(19, 33), (35, 26)]);
        assert_eq!(at(&rows, "FinalPrivateMethod"), private);
        assert_eq!(at(&rows, "FinalStaticMethod"), [(19, 33)]);
    }
    Ok(())
}

#[tokio::test]
async fn platform_ancestors_preserve_protected_signatures_and_generic_substitution() -> Result<()> {
    let code = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/declarations/Platform.java"
    ));
    let rows = findings_at_level("Platform", code, "JDK_1_8").await?;
    assert_eq!(
        at(&rows, "ProtectedMemberInFinalClass"),
        [(5, 5), (6, 5), (10, 5), (14, 5), (18, 5)]
    );
    Ok(())
}
