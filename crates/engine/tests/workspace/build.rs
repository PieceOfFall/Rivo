use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::fs;

#[tokio::test]
async fn javac_build_supports_per_file_compilation_and_real_diagnostics() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("A.java"),
        "public class A { public int get(){return 1;} }\n",
    )?;
    fs::write(
        root.path().join("B.java"),
        "public class B {\n    int get() { return \"oops\"; }\n}\n",
    )?;
    let roots = [root.path().to_owned()];
    let read = Engine::new(&roots, Config::default())?;
    assert!(!read.exposed("build_project"));
    let e = Engine::new(
        &roots,
        Config {
            profile: Profile::Development,
            enhanced: true,
            ..Default::default()
        },
    )?;
    let one = e
        .call(
            "build_project",
            json!({"filesToRebuild":["A.java"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(one["isSuccess"], true, "{one}");
    let broken = e
        .call("build_project", json!({}), Default::default())
        .await?;
    assert_eq!(broken["isSuccess"], false, "{broken}");
    let first = &broken["problems"][0];
    assert_eq!(first["kind"], "ERROR");
    assert_eq!(first["file"], "B.java");
    assert_eq!(first["line"], 2);
    assert!(first["column"].as_u64().unwrap() > 1);
    assert!(
        first["message"]
            .as_str()
            .unwrap()
            .contains("incompatible types")
    );
    fs::write(root.path().join("B.java"), "class B extends A {}")?;
    let repaired = e
        .call("build_project", json!({"rebuild":true}), Default::default())
        .await?;
    assert_eq!(repaired, json!({"isSuccess":true,"problems":[]}));
    assert!(!root.path().join("A.class").exists());
    assert!(
        e.call(
            "build_project",
            json!({"filesToRebuild":["../Escape.java"]}),
            Default::default()
        )
        .await
        .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn build_discovers_an_external_maven_reactor_without_a_shell() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("pom.xml"),
        "<project><artifactId>test</artifactId></project>",
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let wrapper = root.path().join("mvnw");
        fs::write(
            &wrapper,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > args.txt\nprintf '[ERROR] %s/src/Foo.java:[5,2] missing identifier\\n' \"$PWD\"\nexit 1\n",
        )?;
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755))?;
        let e = Engine::new(
            &[root.path().to_owned()],
            Config {
                profile: Profile::Development,
                enhanced: true,
                ..Default::default()
            },
        )?;
        let result = e
            .call("build_project", json!({"rebuild":true}), Default::default())
            .await?;
        assert_eq!(result["isSuccess"], false);
        let problem = &result["problems"][0];
        assert_eq!(problem["file"], "src/Foo.java", "{result}");
        assert_eq!(problem["line"], 5);
        let args = fs::read_to_string(root.path().join("args.txt"))?;
        assert!(args.contains("clean") && args.contains("test-compile"));
    }
    Ok(())
}
