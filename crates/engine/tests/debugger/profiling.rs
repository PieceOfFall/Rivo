//! Public entry points only. Small synthetic recordings avoid an external
//! toolchain in the parser tests. The live test uses the configured JVM.
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::fs;

const READ: &str = "analyze_flight_recording";
const RUN: &str = "profile_run_configuration";

/// One CPULoad event. This handcrafted event has deliberately reordered
/// fields, a vendor field and no checkpoint dependencies.
fn recording(minor: u16) -> Vec<u8> {
    let mut result = vec![0u8; 68];
    result[0..6].copy_from_slice(b"FLR\0\0\x02");
    result[6..8].copy_from_slice(&minor.to_be_bytes());
    result[24..32].copy_from_slice(&68u64.to_be_bytes());
    result[40..48].copy_from_slice(&99u64.to_be_bytes());
    result[56..64].copy_from_slice(&1_000_000_000u64.to_be_bytes());
    result[67] = 1;
    let keys = [
        "root",
        "class",
        "field",
        "id",
        "name",
        "float",
        "4",
        "jdk.CPULoad",
        "12",
        "machineTotal",
        "jvmSystem",
        "jvmUser",
        "extra",
        "private-value",
    ];
    let mut meta = vec![0, 0, 0, 1, keys.len() as u8];
    for s in keys {
        meta.extend([3, s.len() as u8]);
        meta.extend(s.as_bytes());
    }
    meta.extend([0, 0, 2, 1, 2, 3, 6, 4, 5, 0, 1, 2, 3, 8, 4, 7, 4]);
    for name in [12, 9, 10, 11] {
        meta.extend([2, 2, 4, name, 1, 6, 0]);
    }
    let bytes = meta.len() + 2;
    result.extend([(bytes as u8) | 128, (bytes >> 7) as u8]);
    result.extend(meta);
    result.extend([18, 12]);
    for f in [3.0f32, 0.5, 0.125, 0.25] {
        result.extend(f.to_be_bytes());
    }
    let length = (result.len() as u64).to_be_bytes();
    result[8..16].copy_from_slice(&length);
    result
}

#[tokio::test]
async fn versioned_recordings_are_readable_offline_while_launch_requires_trust() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("data.jfr");
    fs::write(&path, [recording(0), recording(1)].concat())?;
    let e = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    assert!(e.exposed(READ));
    assert!(!e.exposed(RUN));
    let strict = Engine::new(
        &[dir.path().to_owned()],
        Config {
            profile: Profile::Autonomous,
            ..Default::default()
        },
    )?;
    assert!(!strict.exposed(READ) && !strict.exposed(RUN));
    let result = e
        .call(READ, json!({"filePath":"data.jfr"}), Default::default())
        .await?;
    assert_eq!(result["recording"]["chunks"], 2);
    assert_eq!(result["recording"]["versions"], json!(["2.0", "2.1"]));
    assert_eq!(result["recording"]["recordedNanos"], 198);
    assert_eq!(
        result["cpu"]["load"],
        json!({"count":2,"machineTotal":0.5,"jvmUser":0.25,"jvmSystem":0.125})
    );
    assert!(!result["warnings"].as_array().unwrap().is_empty());
    assert!(!result.to_string().contains("private-value"));
    Ok(())
}

#[tokio::test]
async fn reject_truncation_bad_offsets_unbounded_counts_and_project_escape() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("project");
    fs::create_dir(&root)?;
    fs::write(dir.path().join("outside.jfr"), recording(0))?;
    let e = Engine::new(
        std::slice::from_ref(&root),
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let file = root.join("data.jfr");
    fs::write(&file, recording(0))?;
    for args in [
        json!({"filePath":"../outside.jfr"}),
        json!({"filePath":"data.jfr","limit":51}),
        json!({"filePath":"data.jfr","limit":0}),
    ] {
        assert!(e.call(READ, args, Default::default()).await.is_err());
    }
    let original = recording(1);
    for (offset, bytes) in [
        (0, &b"XYZ"[..]),
        (4, &[0, 3]),
        (8, &[255; 8]),
        (16, &[255; 8]),
        (24, &[0; 8]),
        (56, &[0; 8]),
        (68, &[0]),
        (74, &[255; 9]),
        (original.len() - 18, &[0]),
    ] {
        let mut input = original.clone();
        input[offset..offset + bytes.len()].copy_from_slice(bytes);
        fs::write(&file, input)?;
        let err = e
            .call(READ, json!({"filePath":"data.jfr"}), Default::default())
            .await
            .unwrap_err();
        assert!(!format!("{err:#}").contains("private-value"));
    }
    let mut truncated = original.clone();
    truncated.pop();
    fs::write(&file, [original, truncated].concat())?;
    assert!(
        e.call(READ, json!({"filePath":"data.jfr"}), Default::default())
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn saved_jvm_launch_profiles_real_waits_and_hides_private_settings() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    if !rivo_toolchain::jdk::tool(&home, "jfr").exists() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join(".run"))?;
    let settings = dir.path().join(".run/Sample.run.xml");
    let xml = r#"<component name="ProjectRunConfigurationManager">
        <configuration type="Application" name="Idle">
        <option name="MAIN_CLASS_NAME" value="Idle" />
        <option name="VM_PARAMETERS" value="-Xmx96m -Dprivate=hide-token" />
        </configuration></component>"#;
    fs::write(&settings, xml)?;
    fs::write(
        dir.path().join("Idle.java"),
        r#"public class Idle {
    public static void main(String[] args) throws Exception {
        System.err.println(System.getProperty("private"));
        Object l = new Object();
        synchronized(l) { l.wait(100L); }
        System.exit(5);
    }
}"#,
    )?;
    let e = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let response = e
        .call(
            RUN,
            json!({"configurationName":"Idle","projectOnly":true}),
            Default::default(),
        )
        .await?;
    assert_eq!(response["exitCode"], 5);
    assert!(!response.to_string().contains("hide-token"));
    assert_eq!(fs::read_to_string(settings)?, xml);
    assert!(response["contention"]["wait"]["count"].as_u64().unwrap() > 0);
    let sites = response["contention"]["sites"].as_array().unwrap();
    assert!(
        sites
            .iter()
            .any(|s| s["filePath"] == "Idle.java" && s["methodName"] == "main" && s["line"] == 5),
        "{sites:?}"
    );
    let cache = e.workspace(None)?.project.cache_dir()?;
    assert!(
        fs::read_dir(cache)?
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().starts_with("flight-"))
    );
    Ok(())
}
