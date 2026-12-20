//! Project, module, declaration and member boundaries for framework inspections.
use super::{Command, Config, Engine, Path, PathBuf, Result, compile, ensure, fs, json};

fn mapping_annotations(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for (package, name, meta, value) in [
        ("stereotype", "Component", "", false),
        ("stereotype", "Service", "@Component", false),
        ("stereotype", "Controller", "@Component", false),
        (
            "context.annotation",
            "Configuration",
            "@org.springframework.stereotype.Component",
            false,
        ),
        ("context.annotation", "Bean", "", false),
        ("web.bind.annotation", "RequestMapping", "", true),
        ("web.bind.annotation", "GetMapping", "@RequestMapping", true),
        (
            "web.bind.annotation",
            "PostMapping",
            "@RequestMapping",
            true,
        ),
        (
            "web.bind.annotation",
            "RestController",
            "@org.springframework.stereotype.Controller",
            false,
        ),
    ] {
        let path = dir.join(format!("{name}.java"));
        let value = if value {
            "String[] value() default {};"
        } else {
            ""
        };
        fs::write(
            &path,
            format!(
                "package org.springframework.{package}; {meta} public @interface {name} {{ {value} }}"
            ),
        )?;
        files.push(path);
    }
    Ok(files)
}

#[tokio::test]
async fn spring_class_and_mapping_providers_have_different_library_scopes() -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let files = mapping_annotations(tmp.path())?;
    compile(&jdk, tmp.path(), files.clone())?;
    let mf = tmp.path().join("manifest");
    fs::write(&mf, "Implementation-Version: 7.0.11\n\n")?;
    let empty = tmp.path().join("empty");
    fs::create_dir(&empty)?;
    let marker = tmp.path().join("spring-webmvc-7.0.11.jar");
    let out = Command::new(jdk.join("bin/jar"))
        .current_dir(&empty)
        .arg("cf")
        .arg(&marker)
        .arg(".")
        .output()?;
    ensure!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut mismatches = Vec::new();
    for (case, core, web) in [
        ("missing", false, false),
        ("source", false, false),
        ("unversioned", false, false),
        ("core", true, false),
        ("web", false, true),
        ("both", true, true),
    ] {
        let root = tempfile::tempdir()?;
        let lib = root.path().join("lib");
        fs::create_dir(&lib)?;
        match case {
            "missing" => {}
            "source" => {
                for path in &files {
                    fs::copy(path, root.path().join(path.file_name().unwrap()))?;
                }
            }
            _ => {
                let jar = lib.join(if core || case == "unversioned" {
                    "spring-core-7.0.11.jar"
                } else {
                    "api.jar"
                });
                fs::copy(tmp.path().join("lib/api.jar"), &jar)?;
                if core {
                    let out = Command::new(jdk.join("bin/jar"))
                        .arg("ufm")
                        .arg(jar)
                        .arg(&mf)
                        .output()?;
                    ensure!(
                        out.status.success(),
                        "{}",
                        String::from_utf8_lossy(&out.stderr)
                    );
                }
            }
        }
        if web {
            fs::copy(&marker, lib.join(marker.file_name().unwrap()))?;
        }
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/inspections/entry_points/MappedHooks.java"),
            root.path().join("MappedHooks.java"),
        )?;
        let engine = Engine::new(&[root.path().into()], Config::default())?;
        let out = engine
            .call(
                "lint_files",
                json!({"files":["MappedHooks.java"],"min_severity":"warning"}),
                Default::default(),
            )
            .await?;
        let item = &out["items"][0];
        ensure!(
            item["filePath"] == "MappedHooks.java"
                && item["notAnalyzedReason"].is_null()
                && item["timedOut"] != true,
            "{item}"
        );
        let mut got = item["problems"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["inspectionId"] == "unused")
            .map(|r| (r["line"].as_u64().unwrap(), r["column"].as_u64().unwrap()))
            .collect::<Vec<_>>();
        let mut expected = vec![
            (19, 19),
            (25, 10),
            (31, 7),
            (35, 10),
            (41, 10),
            (44, 18),
            (44, 31),
            (45, 16),
            (45, 31),
            (46, 7),
            (46, 20),
        ];
        if !core {
            expected.extend([(14, 14), (23, 7), (39, 7)]);
        }
        if !(core && web) {
            expected.extend([(15, 40), (16, 42), (17, 29), (24, 39), (32, 41), (33, 29)]);
        }
        if case == "missing" {
            expected.extend([(18, 46), (34, 26), (40, 25)]);
        }
        got.sort_unstable();
        expected.sort_unstable();
        if got != expected {
            mismatches.push((case, expected, got));
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:?}");
    Ok(())
}

fn bean_fixture(dir: &Path) -> Result<()> {
    mapping_annotations(dir)?;
    for (pkg, name, body) in [
        ("jakarta.annotation", "Resource", ""),
        ("org.aspectj.lang.annotation", "Aspect", ""),
        ("org.aspectj.lang.annotation", "After", "String value();"),
        ("org.aspectj.lang.annotation", "Pointcut", "String value();"),
        ("org.springframework.context.event", "EventListener", ""),
        (
            "org.springframework.beans.factory.annotation",
            "Autowired",
            "boolean required() default true;",
        ),
    ] {
        fs::write(
            dir.join(format!("{name}.java")),
            format!("package {pkg}; public @interface {name} {{ {body} }}"),
        )?;
    }
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/inspections/entry_points/BeanHooks.java"),
        dir.join("BeanHooks.java"),
    )?;
    Ok(())
}

#[tokio::test]
async fn spring_entry_methods_and_aspect_advice_do_not_hide_helpers() -> Result<()> {
    let root = tempfile::tempdir()?;
    bean_fixture(root.path())?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let out = engine
        .call(
            "lint_files",
            json!({"files":["BeanHooks.java"],"min_severity":"warning"}),
            Default::default(),
        )
        .await?;
    let item = &out["items"][0];
    ensure!(
        item["filePath"] == "BeanHooks.java"
            && item["notAnalyzedReason"].is_null()
            && item["timedOut"] != true,
        "{item}"
    );
    let mut got = item["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["inspectionId"] == "unused")
        .map(|r| (r["line"].as_u64().unwrap(), r["column"].as_u64().unwrap()))
        .collect::<Vec<_>>();
    got.sort_unstable();
    assert_eq!(
        got,
        [
            (21, 35),
            (22, 34),
            (23, 30),
            (26, 10),
            (30, 7),
            (31, 45),
            (32, 34),
            (33, 5),
            (34, 42),
            (35, 10),
            (38, 7),
            (39, 27),
            (40, 38),
            (42, 10),
            (49, 10),
            (53, 53),
            (54, 16),
            (54, 26),
            (54, 44)
        ]
    );
    Ok(())
}

fn module(root: &Path, jdk: &Path, version: &str, tests: bool) -> Result<()> {
    fs::create_dir_all(root.join(".idea"))?;
    fs::create_dir_all(root.join("src"))?;
    fs::create_dir_all(root.join("empty"))?;
    bean_fixture(&root.join("src"))?;
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><modules><module filepath="$PROJECT_DIR$/app.iml"/></modules></project>"#,
    )?;
    fs::write(
        root.join("app.iml"),
        format!(
            r#"<module><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17">
        <content url="file://$MODULE_DIR$">
        <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="{tests}" />
        </content>
        <orderEntry type="module-library"><library><CLASSES>
        <root url="jar://$MODULE_DIR$/spring-core-4.3.0.jar!/" />
        </CLASSES></library></orderEntry></component></module>"#
        ),
    )?;
    let manifest = root.join("manifest");
    fs::write(&manifest, format!("Implementation-Version: {version}\n\n"))?;
    let output = Command::new(jdk.join("bin/jar"))
        .current_dir(root.join("empty"))
        .arg("cfm")
        .arg(root.join("spring-core-4.3.0.jar"))
        .arg(&manifest)
        .arg(".")
        .output()?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[tokio::test]
async fn field_injection_distinguishes_read_write_version_source_set_and_anchor() -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    for (version, tests, recommendations) in [
        ("4.2.9", false, false),
        ("4.3.0", true, false),
        ("4.3.0", false, true),
    ] {
        let root = tempfile::tempdir()?;
        module(root.path(), &jdk, version, tests)?;
        let engine = Engine::new(&[root.path().into()], Config::default())?;
        let out = engine
            .call(
                "lint_files",
                json!({"files":["src/BeanHooks.java"],"min_severity":"warning"}),
                Default::default(),
            )
            .await?;
        let item = &out["items"][0];
        ensure!(
            item["filePath"] == "src/BeanHooks.java"
                && item["notAnalyzedReason"].is_null()
                && item["timedOut"] != true,
            "{item}"
        );
        let rows = item["problems"].as_array().unwrap();
        let mut actual = rows
            .iter()
            .filter(|r| {
                r["inspectionId"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("Spring"))
            })
            .map(|r| {
                (
                    r["line"].as_u64().unwrap(),
                    r["column"].as_u64().unwrap(),
                    r["severity"].as_str().unwrap(),
                    r["inspectionId"].as_str().unwrap(),
                    r["description"].as_str().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        let mut expected = vec![
            (
                32,
                34,
                "WARNING",
                "SpringStaticMembersAutowiring",
                "Don't autowire static members",
            ),
            (
                39,
                6,
                "ERROR",
                "SpringJavaInjectionPointsAutowiringInspection",
                "Autowired members must be defined in valid Spring bean (@Component|@Service|...)",
            ),
        ];
        if recommendations {
            for line in [21, 23, 31, 32] {
                expected.push((
                    line,
                    5,
                    "WEAK WARNING",
                    "SpringAutowiredFieldsWarningInspection",
                    "Field injection is not recommended",
                ));
            }
        }
        actual.sort_unstable();
        expected.sort_unstable();
        assert_eq!(actual, expected, "version {version} test root {tests}");
        let mut fields = rows
            .iter()
            .filter(|r| {
                r["inspectionId"] == "unused"
                    && r["description"].as_str().unwrap().contains("field ")
            })
            .map(|r| {
                (
                    r["line"].as_u64().unwrap(),
                    r["description"].as_str().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        fields.sort_unstable();
        assert_eq!(
            fields,
            [
                (
                    21,
                    "Private field 'dependency' is assigned but never accessed"
                ),
                (22, "Private field 'shared' is never used"),
                (23, "Private field 'custom' is assigned but never accessed"),
                (
                    31,
                    "Package-private field 'dependency' is assigned but never accessed"
                ),
                (
                    32,
                    "Package-private field 'global' is assigned but never accessed"
                ),
                (
                    39,
                    "Package-private field 'dependency' is assigned but never accessed"
                ),
            ]
        );
    }
    Ok(())
}
