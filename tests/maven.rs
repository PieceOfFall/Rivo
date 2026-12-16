//! Offline dependency discovery through a real CLI, with no JVM or shell
//! available to the child process. Fixture repositories are private per test.
use anyhow::Result;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn pom(root: &Path, body: &str) -> Result<()> {
    fs::create_dir_all(root)?;
    fs::write(
        root.join("pom.xml"),
        format!("<project><modelVersion>4.0.0</modelVersion>{body}</project>"),
    )?;
    Ok(())
}
fn install(repo: &Path, name: &str, version: &str, body: &str) -> Result<()> {
    let dir = repo.join("sample").join(name).join(version);
    fs::create_dir_all(&dir)?;
    fs::write(
        dir.join(format!("{name}-{version}.pom")),
        format!(
            "<project><modelVersion>4.0.0</modelVersion><groupId>sample</groupId><artifactId>{name}</artifactId><version>{version}</version>{body}</project>"
        ),
    )?;
    Ok(())
}
fn run(tmp: &Path, tool: &str, args: Value) -> Result<Value> {
    let out = Command::new(env!("CARGO_BIN_EXE_rivo"))
        .env_clear()
        .env("HOME", tmp)
        .env("TMPDIR", tmp)
        .env("PATH", tmp.join("missing"))
        .env("RIVO_MAVEN_REPO", tmp.join("repo"))
        .env("RIVO_CACHE_DIR", tmp.join("cache"))
        .env("FAKE_TOKEN", "private-name")
        .arg("--root")
        .arg(tmp.join("app"))
        .args(["--enhanced", "call", tool, &args.to_string()])
        .output()?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let result: Value = if tool == "read_file" {
        Value::String(String::from_utf8(out.stdout)?)
    } else {
        serde_json::from_slice(&out.stdout)?
    };
    assert!(!result.to_string().contains("private-name"));
    Ok(result)
}
fn lib<'a>(report: &'a Value, name: &str) -> &'a Value {
    report["libraries"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == name)
        .unwrap_or_else(|| panic!("{name} missing {report}"))
}

#[test]
fn local_bom_and_parent_manage_transitive_versions_and_respect_dependency_edges() -> Result<()> {
    let d = tempfile::tempdir()?;
    let app = d.path().join("app");
    let repo = d.path().join("repo");
    pom(
        &app,
        r#"
        <parent><groupId>sample</groupId><artifactId>parent</artifactId><version>1</version><relativePath/></parent>
        <artifactId>app</artifactId>
        <properties><java.version>1.8</java.version></properties>
        <dependencies>
          <dependency><groupId>sample</groupId><artifactId>starter</artifactId>
            <exclusions><exclusion><groupId>sample</groupId><artifactId>blocked</artifactId></exclusion></exclusions>
          </dependency>
          <dependency><groupId>sample</groupId><artifactId>local</artifactId><version>1</version><scope>test</scope></dependency>
        </dependencies>"#,
    )?;
    fs::write(app.join("mvnw"), "#!/bin/sh\ntouch unexpected\n")?;
    install(
        &repo,
        "parent",
        "1",
        r#"
        <packaging>pom</packaging><properties><bom.version>2</bom.version></properties>
        <dependencyManagement><dependencies>
          <dependency><groupId>sample</groupId><artifactId>bom</artifactId><version>${bom.version}</version><scope>import</scope><type>pom</type></dependency>
        </dependencies></dependencyManagement>"#,
    )?;
    install(
        &repo,
        "bom",
        "2",
        r#"
        <packaging>pom</packaging><properties><core.version>3</core.version></properties>
        <dependencyManagement><dependencies>
          <dependency><groupId>sample</groupId><artifactId>starter</artifactId><version>1</version></dependency>
          <dependency><groupId>sample</groupId><artifactId>core</artifactId><version>${core.version}</version></dependency>
        </dependencies></dependencyManagement>"#,
    )?;
    install(
        &repo,
        "starter",
        "1",
        r#"
        <dependencies>
          <dependency><groupId>sample</groupId><artifactId>core</artifactId><version>1</version></dependency>
          <dependency><groupId>sample</groupId><artifactId>blocked</artifactId><version>1</version></dependency>
          <dependency><groupId>sample</groupId><artifactId>opt</artifactId><version>1</version><optional>true</optional></dependency>
          <dependency><groupId>sample</groupId><artifactId>run</artifactId><version>1</version><scope>runtime</scope></dependency>
        </dependencies>"#,
    )?;
    for (n, v) in [
        ("core", "3"),
        ("core", "1"),
        ("blocked", "1"),
        ("opt", "1"),
        ("local", "1"),
        ("run", "1"),
    ] {
        install(&repo, n, v, "")?;
    }
    let report = run(
        d.path(),
        "analyze_dependencies",
        json!({"module":"app","resolveLibraries":true,"classpath":"runtime"}),
    )?;
    assert_eq!(report["resolution"], "maven-local");
    assert_eq!(report["libraries"]["total"], 3, "{report}");
    let core = lib(&report, "sample:core");
    assert_eq!(core["version"], "3");
    assert_eq!(core["managedBy"], "sample:bom:2");
    assert_eq!(
        core["path"],
        json!(["sample:app:1", "sample:starter:1", "sample:core:3"])
    );
    assert_eq!(core["descriptorAvailable"], true);
    assert_eq!(core["jarAvailable"], false);
    assert_eq!(lib(&report, "sample:run")["scope"], "runtime");
    let compile = run(
        d.path(),
        "analyze_dependencies",
        json!({"resolveLibraries":true,"classpath":"compile"}),
    )?;
    assert_eq!(compile["libraries"]["total"], 2);
    let tests = run(
        d.path(),
        "analyze_dependencies",
        json!({"resolveLibraries":true,"classpath":"test","library":"sample:local"}),
    )?;
    assert_eq!(tests["libraries"]["total"], 1);
    assert_eq!(lib(&tests, "sample:local")["scope"], "test");
    assert!(!app.join("unexpected").exists());
    Ok(())
}

#[test]
fn local_pom_relocation_changes_the_coordinate_and_stops_at_cycles() -> Result<()> {
    let d = tempfile::tempdir()?;
    let app = d.path().join("app");
    let repo = d.path().join("repo");
    pom(
        &app,
        r#"
      <groupId>sample</groupId><artifactId>app</artifactId><version>1</version>
      <dependencies>
        <dependency><groupId>sample</groupId><artifactId>old</artifactId><version>1</version></dependency>
        <dependency><groupId>sample</groupId><artifactId>loop</artifactId><version>1</version></dependency>
      </dependencies>"#,
    )?;
    let moved = |name: &str| {
        format!(
            "<distributionManagement><relocation><artifactId>{name}</artifactId></relocation></distributionManagement>"
        )
    };
    install(&repo, "old", "1", &moved("modern"))?;
    install(
        &repo,
        "modern",
        "1",
        r#"<dependencies>
        <dependency><groupId>sample</groupId><artifactId>sub</artifactId><version>2</version></dependency>
      </dependencies>"#,
    )?;
    install(&repo, "sub", "2", "")?;
    install(&repo, "loop", "1", &moved("cycle"))?;
    install(&repo, "cycle", "1", &moved("loop"))?;
    let report = run(
        d.path(),
        "analyze_dependencies",
        json!({"classpath":"compile"}),
    )?;
    let modern = lib(&report, "sample:modern");
    assert_eq!(modern["relocatedFrom"], "sample:old:1");
    assert_eq!(
        lib(&report, "sample:sub")["path"],
        json!(["sample:app:1", "sample:modern:1", "sample:sub:2"])
    );
    assert!(
        report["libraries"]["warnings"]
            .to_string()
            .contains("relocation")
    );
    assert_eq!(report["libraries"]["total"], 2);
    Ok(())
}

#[test]
fn boot_metadata_can_come_from_a_transitive_jar_but_not_from_test_only_scope() -> Result<()> {
    let Ok(jdk) = std::env::var("JAVA_HOME") else {
        return Ok(());
    };
    let d = tempfile::tempdir()?;
    let app = d.path().join("app");
    let repo = d.path().join("repo");
    pom(
        &app,
        r#"
      <groupId>sample</groupId><artifactId>app</artifactId><version>1</version>
      <dependencies>
        <dependency><groupId>sample</groupId><artifactId>starter</artifactId><version>1</version></dependency>
        <dependency><groupId>sample</groupId><artifactId>test</artifactId><version>1</version><scope>test</scope></dependency>
      </dependencies>"#,
    )?;
    install(
        &repo,
        "starter",
        "1",
        r#"<dependencies>
        <dependency><groupId>sample</groupId><artifactId>autoconfigure</artifactId><version>1</version></dependency>
        <dependency><groupId>sample</groupId><artifactId>native</artifactId><classifier>${os.dynamic}</classifier><optional>true</optional></dependency>
      </dependencies>"#,
    )?;
    let meta = d.path().join("META-INF");
    fs::create_dir_all(&meta)?;
    for (name, entry) in [
        ("starter", ""),
        ("test", "sample.ShouldNotLoad"),
        ("autoconfigure", "sample.Startup"),
    ] {
        if name != "starter" {
            install(&repo, name, "1", "")?;
        }
        fs::write(
            meta.join("spring.factories"),
            format!("org.springframework.boot.autoconfigure.EnableAutoConfiguration={entry}\n"),
        )?;
        let jar = repo.join(format!("sample/{name}/1/{name}-1.jar"));
        let ok = Command::new(Path::new(&jdk).join("bin/jar"))
            .current_dir(d.path())
            .arg("cf")
            .arg(jar)
            .arg("META-INF")
            .status()?;
        assert!(ok.success());
    }
    let report = run(d.path(), "trace_spring_autoconfiguration", json!({}))?;
    assert_eq!(report["total"], 1, "{report}");
    assert_eq!(report["items"][0]["className"], "sample.Startup");
    let path = report["items"][0]["origins"][0]["filePath"]
        .as_str()
        .unwrap();
    let entry = run(d.path(), "read_file", json!({"file_path":path}))?;
    assert!(entry.to_string().contains("sample.Startup"), "{entry}");
    let compile = run(
        d.path(),
        "analyze_dependencies",
        json!({"classpath":"compile"}),
    )?;
    assert_eq!(compile["libraries"]["incomplete"], false, "{compile}");
    Ok(())
}

#[test]
fn dependency_management_cannot_promote_transitive_test_or_provided_edges() -> Result<()> {
    let d = tempfile::tempdir()?;
    let repo = d.path().join("repo");
    let edge = |name: &str, scope: &str| {
        format!(
            "<dependency><groupId>sample</groupId><artifactId>{name}</artifactId><version>1</version><classifier>linux-x86_64</classifier><scope>{scope}</scope></dependency>"
        )
    };
    let managed = ["internal", "servlet", "needed"]
        .map(|k| edge(k, "runtime"))
        .join("");
    pom(&d.path().join("app"),&format!(
        "<groupId>sample</groupId><artifactId>app</artifactId><version>1</version>
        <dependencyManagement><dependencies>{managed}</dependencies></dependencyManagement>
        <dependencies><dependency><groupId>sample</groupId><artifactId>starter</artifactId><version>1</version></dependency></dependencies>"
    ))?;
    let private = edge("internal", "test") + &edge("servlet", "provided");
    let needed = edge("needed", "runtime");
    install(
        &repo,
        "starter",
        "1",
        &format!("<dependencies>{private}{needed}</dependencies>"),
    )?;
    install(&repo, "needed", "1", "")?;
    for scope in ["runtime", "test"] {
        let report = run(d.path(), "analyze_dependencies", json!({"classpath":scope}))?;
        let items = report["libraries"]["items"].as_array().unwrap();
        assert_eq!(
            items
                .iter()
                .map(|i| i["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["sample:starter", "sample:needed"]
        );
        assert_eq!(lib(&report, "sample:needed")["classifier"], "linux-x86_64");
        assert_eq!(report["libraries"]["warnings"], json!([]));
    }
    Ok(())
}
