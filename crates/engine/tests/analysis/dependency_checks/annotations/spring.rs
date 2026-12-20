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
    fs::write(
        &manifest,
        if version.is_empty() {
            "Manifest-Version: 1.0\n\n".to_owned()
        } else {
            format!("Implementation-Version: {version}\n\n")
        },
    )?;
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

async fn unused_in(root: &Path, file: &str) -> Result<Vec<(u64, u64, String)>> {
    let engine = Engine::new(&[root.into()], Config::default())?;
    let out = engine
        .call(
            "lint_files",
            json!({"files":[file],"min_severity":"warning"}),
            Default::default(),
        )
        .await?;
    let item = &out["items"][0];
    ensure!(
        item["filePath"] == file && item["notAnalyzedReason"].is_null() && item["timedOut"] != true,
        "{item}"
    );
    let mut rows = item["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["inspectionId"] == "unused")
        .map(|r| {
            (
                r["line"].as_u64().unwrap(),
                r["column"].as_u64().unwrap(),
                r["description"].as_str().unwrap().to_string(),
            )
        })
        .collect::<Vec<_>>();
    rows.sort_unstable();
    Ok(rows)
}

#[tokio::test]
async fn service_connections_require_spring_and_do_not_implicitly_read_private_fields() -> Result<()>
{
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    for (version, expected) in [
        (None, vec![9, 10, 11, 12, 13, 14, 15, 16, 20]),
        (Some(""), vec![9, 11, 13, 15, 16, 20]),
        (Some("7.1.0"), vec![9, 11, 13, 15]),
    ] {
        let root = tempfile::tempdir()?;
        let src = root.path().join("src");
        if let Some(v) = version {
            module(root.path(), &jdk, v, false)?;
        } else {
            fs::create_dir(&src)?;
            mapping_annotations(&src)?;
        }
        for (name, pkg, meta) in [
            (
                "ServiceConnection",
                "org.springframework.boot.testcontainers.service.connection",
                "",
            ),
            ("Container", "org.testcontainers.junit.jupiter", ""),
            (
                "SpringBootConfiguration",
                "org.springframework.boot",
                "@org.springframework.context.annotation.Configuration",
            ),
            (
                "SpringBootApplication",
                "org.springframework.boot.autoconfigure",
                "@org.springframework.boot.SpringBootConfiguration",
            ),
        ] {
            fs::write(
                src.join(format!("{name}.java")),
                format!("package {pkg}; {meta} public @interface {name} {{}}"),
            )?;
        }
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/inspections/entry_points/BootHooks.java"),
            src.join("BootHooks.java"),
        )?;
        let rows = unused_in(root.path(), "src/BootHooks.java").await?;
        assert_eq!(
            rows.iter().map(|r| r.0).collect::<Vec<_>>(),
            expected,
            "{version:?} {rows:?}"
        );
        let private = &rows.iter().find(|r| r.0 == 13).unwrap().2;
        assert_eq!(
            private,
            if version.is_some() {
                "Private field 'hidden' is assigned but never accessed"
            } else {
                "Private field 'hidden' is never used"
            }
        );
    }
    Ok(())
}

#[tokio::test]
async fn overload_fanout_does_not_displace_compiled_annotation_declarations() -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    for count in [1, 128] {
        let root = tempfile::tempdir()?;
        module(root.path(), &jdk, "7.0.11", false)?;
        let input = tempfile::tempdir()?;
        let mut files = mapping_annotations(input.path())?;
        for (name, meta) in [
            ("Scene", "org.springframework.stereotype.Controller"),
            (
                "Route",
                "org.springframework.web.bind.annotation.GetMapping",
            ),
        ] {
            let path = input.path().join(format!("{name}.java"));
            fs::write(
                &path,
                format!("package api; @{meta} public @interface {name} {{}}"),
            )?;
            files.push(path);
        }
        let mut text = String::from(
            "package api; public class Catalog { public static void select(String x) {}",
        );
        for i in 0..count {
            text.push_str(&format!(
                " public static class Choice{i} {{}} public static void select(Choice{i} x) {{}}"
            ));
        }
        text.push('}');
        let path = input.path().join("Catalog.java");
        fs::write(&path, text)?;
        files.push(path);
        compile(&jdk, input.path(), files)?;
        let project = tempfile::tempdir()?;
        let project = project.path();
        fs::create_dir_all(project.join("lib"))?;
        let mf = input.path().join("version");
        fs::write(&mf, "Implementation-Version: 7.0.11\n\n")?;
        let dep = project.join("lib/spring-core-7.0.11.jar");
        fs::copy(input.path().join("lib/api.jar"), &dep)?;
        let output = Command::new(jdk.join("bin/jar"))
            .arg("ufm")
            .arg(dep)
            .arg(&mf)
            .output()?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        fs::copy(
            root.path().join("spring-core-4.3.0.jar"),
            project.join("lib/spring-webmvc-7.0.11.jar"),
        )?;
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/inspections/entry_points/LoadedHooks.java"),
            project.join("LoadedHooks.java"),
        )?;
        let got = unused_in(project, "LoadedHooks.java").await?;
        assert_eq!(
            got.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(),
            [(10, 17), (13, 7), (14, 17)],
            "overloads {count} {got:?}"
        );
    }
    Ok(())
}
