//! Inspection profile names, emitted IDs and source suppressions have
//! separate roles even when most inspections use the same spelling.
use super::{Config, Engine, Result, at, findings, fs, workspace};

const RAW: &str = "RawUseOfParameterizedType";

#[tokio::test]
async fn raw_superclass_uses_the_recorded_inspection_id() -> Result<()> {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/inspections/usage_search/Classes.java"
    ));
    let (_root, engine) = workspace(&[("Classes.java", source)])?;
    let rows = findings(&engine, "Classes", "warning").await?;
    assert_eq!(at(&rows, RAW), [(19, 21)]);
    assert!(at(&rows, "rawtypes").is_empty());
    assert!(rows.iter().any(|p| {
        p["inspectionId"] == RAW
            && p["severity"] == "WARNING"
            && p["description"] == "Raw use of parameterized class 'Superclass'"
    }));
    Ok(())
}

#[tokio::test]
async fn profile_short_name_and_source_ids_select_different_controls() -> Result<()> {
    let java = r#"package tester;
public class Types {
    Box plain;
    @SuppressWarnings("rawtypes")
    Box primary;
    @SuppressWarnings("RawUseOfParameterized")
    Box alternative;
    @SuppressWarnings("RawUseOfParameterizedType")
    Box shortName;
    Box<String> parameterized;
}
class Box<T> {}"#;
    let (dir, initial) = workspace(&[("Types.java", java)])?;
    let rows = findings(&initial, "Types", "warning").await?;
    assert_eq!(at(&rows, RAW), [(3, 5), (9, 5)]);
    assert!(at(&rows, "rawtypes").is_empty());

    let profiles = dir.path().join(".idea/inspectionProfiles");
    fs::create_dir_all(&profiles)?;
    for (enabled, expected) in [(true, vec![(3, 5), (9, 5)]), (false, vec![])] {
        fs::write(
            profiles.join("Project_Default.xml"),
            format!(
                r#"<component name="InspectionProjectProfileManager"><profile version="1.0">
                <option name="myName" value="Project Default"/>
                <inspection_tool class="{RAW}" enabled="{enabled}" level="ERROR" enabled_by_default="{enabled}"/>
                </profile></component>"#
            ),
        )?;
        let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
        let rows = findings(&engine, "Types", "warning").await?;
        assert_eq!(at(&rows, RAW), expected);
        assert!(at(&rows, "rawtypes").is_empty());
        for problem in rows.iter().filter(|p| p["inspectionId"] == RAW) {
            assert_eq!(problem["severity"], "ERROR");
            assert_eq!(problem["description"], "Raw use of parameterized class 'Box'");
        }
    }
    Ok(())
}
