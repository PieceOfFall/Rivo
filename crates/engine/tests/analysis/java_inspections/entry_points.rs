//! Exercise actual entry points separately from implicit use of one member.
use super::{Result, at, findings, fs, workspace};

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/inspections/entry_points/",
            $name,
            ".java"
        ))
    };
}

#[tokio::test]
async fn marker_annotations_do_not_hide_declarations_or_sibling_parameters() -> Result<()> {
    let (_root, engine) = workspace(&[
        ("Marker.java", "package tester; public @interface Marker {}"),
        ("FlagTest.java", fixture!("FlagTest")),
    ])?;
    let rows = findings(&engine, "FlagTest", "warning").await?;
    assert_eq!(
        at(&rows, "unused"),
        [
            (5, 19),
            (6, 17),
            (6, 29),
            (7, 25),
            (7, 44),
            (8, 61),
            (10, 17),
            (10, 98),
            (11, 41),
            (11, 51),
            (14, 15),
            (15, 27),
            (16, 26),
            (18, 7),
            (19, 32),
            (22, 42),
            (25, 17),
            (25, 29),
            (26, 16),
            (28, 7),
            (28, 37),
            (28, 49)
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn injected_methods_lifecycle_hooks_generated_code_and_plain_parameters_have_distinct_scopes()
-> Result<()> {
    let (root, engine) = workspace(&[("Entrypoint.java", fixture!("Entrypoint"))])?;
    for (package, name) in [
        ("javax.ws.rs", "GET"),
        ("javax.annotation", "PostConstruct"),
        ("javax.annotation", "Generated"),
    ] {
        let dir = root.path().join("src").join(package.replace('.', "/"));
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join(format!("{name}.java")),
            format!(
                "package {package}; public @interface {name} {{ String value() default \"\"; }}"
            ),
        )?;
    }
    let rows = findings(&engine, "Entrypoint", "warning").await?;
    assert_eq!(
        at(&rows, "unused"),
        [
            (6, 16),
            (7, 17),
            (7, 27),
            (11, 17),
            (11, 26),
            (13, 7),
            (14, 42),
            (16, 17),
            (18, 7),
            (19, 17),
            (19, 50),
            (25, 7),
            (27, 17),
            (27, 27)
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn a_class_annotation_only_protects_its_members_in_enhanced_mode() -> Result<()> {
    let (root, strict) = workspace(&[
        (
            "Outer.java",
            "package tester;\n@interface Plugin { @interface Mapping {} }\n@Plugin.Mapping\nclass Outer {\n  public int read(){return 0;}\n  void helper(){}\n  private void dead(){}\n  public int n;\n}",
        ),
        (
            "Ordinary.java",
            "package tester;\nclass Ordinary {\n  public int read(){return 0;}\n  void helper(){}\n  private void dead(){}\n  public int n;\n}",
        ),
    ])?;
    let enhanced = rivo_engine::Engine::new(
        &[root.path().into()],
        rivo_engine::Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    for (engine, annotated) in [(&strict, true), (&enhanced, false)] {
        for (file, expected) in [("Outer", annotated), ("Ordinary", true)] {
            let rows = findings(engine, file, "warning").await?;
            let has_unused = |name: &str| {
                rows.iter().any(|p| {
                    p["inspectionId"] == "unused"
                        && p["description"].as_str().is_some_and(|s| s.contains(name))
                })
            };
            for name in ["read()", "helper()", "dead()", "'n'"] {
                assert_eq!(has_unused(name), expected, "{file} {name} {rows:?}");
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn unknown_annotations_do_not_create_constructor_entry_points_in_idea_mode() -> Result<()> {
    let (_root, engine) = workspace(&[
        (
            "Managed.java",
            "package tester; public class Managed { @external.Inject public Managed(String input) { System.out.print(input); } }",
        ),
        (
            "Owned.java",
            "package tester; @interface MetaTag {} public class Owned { @MetaTag public Owned(String input) { System.out.print(input); } }",
        ),
    ])?;
    for name in ["Owned", "Managed"] {
        let rows = findings(&engine, name, "warning").await?;
        let mut labels: Vec<_> = rows
            .iter()
            .filter(|p| p["inspectionId"] == "unused")
            .map(|p| p["description"].as_str().unwrap())
            .collect();
        labels.sort_unstable();
        assert_eq!(
            labels,
            [
                format!("Class '{name}' is never used"),
                format!("Constructor '{name}(java.lang.String)' is never used")
            ]
        );
    }
    Ok(())
}

#[tokio::test]
async fn entry_point_patterns_and_meta_annotations_are_read_from_the_project() -> Result<()> {
    let (root, engine) = workspace(&[("Hook.java", fixture!("Hook"))])?;
    let misc = root.path().join(".idea/misc.xml");
    let config = r#"<component name="EntryPointsManager">
      <list size="2">
        <item index="0" class="java.lang.String" itemvalue="tester.Marker"/>
        <item index="1" class="java.lang.String" itemvalue="hooks.*"/>
      </list>
    </component></project>"#;
    fs::write(
        &misc,
        fs::read_to_string(&misc)?.replace("</project>", config),
    )?;
    let hook = root.path().join("src/hooks");
    fs::create_dir_all(&hook)?;
    fs::write(
        hook.join("Launch.java"),
        "package hooks; public @interface Launch {}",
    )?;
    let rows = findings(&engine, "Hook", "warning").await?;
    assert_eq!(
        at(&rows, "unused"),
        [
            (8, 17),
            (8, 27),
            (14, 26),
            (14, 35),
            (15, 17),
            (15, 43),
            (22, 19),
            (24, 7),
            (25, 17),
            (27, 7),
            (28, 33),
            (28, 43)
        ],
        "{rows:?}"
    );
    fs::write(
        &misc,
        fs::read_to_string(&misc)?.replace(config, "</project>"),
    )?;
    let rows = findings(&engine, "Hook", "warning").await?;
    let positions = at(&rows, "unused");
    for position in [(11, 25), (12, 24), (13, 29), (21, 25)] {
        assert!(positions.contains(&position), "{position:?} {positions:?}");
    }
    Ok(())
}

fn modular() -> Result<(tempfile::TempDir, std::sync::Arc<super::Engine>)> {
    let (root, engine) = workspace(&[("Api.java", fixture!("Api"))])?;
    let base = root.path();
    fs::write(
        base.join(".idea/modules.xml"),
        r#"<project><component name="ProjectModuleManager"><modules>
    <module fileurl="file://$PROJECT_DIR$/code.iml" filepath="$PROJECT_DIR$/code.iml"/>
    </modules></component></project>"#,
    )?;
    fs::write(
        base.join("code.iml"),
        r#"<module type="JAVA_MODULE" version="4"><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17">
    <content url="file://$MODULE_DIR$"><sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/>
    <sourceFolder url="file://$MODULE_DIR$/tests" isTestSource="true"/></content>
    <orderEntry type="inheritedJdk" /><orderEntry type="sourceFolder" forTests="false"/></component></module>"#,
    )?;
    let path = base.join(".idea/misc.xml");
    fs::write(
        &path,
        fs::read_to_string(&path)?
            .replace("JDK_1_8", "JDK_17")
            .replace("temurin8", "temurin21"),
    )?;
    Ok((root, engine))
}

#[tokio::test]
async fn exported_packages_require_a_visible_enclosing_chain_and_the_same_source_set() -> Result<()>
{
    let (root, engine) = modular()?;
    let path = root.path().join("src/module-info.java");
    fs::create_dir_all(root.path().join("tests"))?;
    fs::write(
        root.path().join("tests/module-info.java"),
        "module other { exports tester; }",
    )?;
    let internal = [
        (2, 14),
        (3, 12),
        (4, 12),
        (5, 25),
        (6, 28),
        (7, 26),
        (8, 18),
        (9, 18),
        (10, 24),
        (11, 17),
        (12, 26),
        (14, 7),
        (15, 25),
    ];
    let exposed = [
        (4, 12),
        (7, 26),
        (8, 18),
        (10, 24),
        (11, 17),
        (14, 7),
        (15, 25),
    ];
    for (directive, expected) in [
        ("opens tester;", internal.as_slice()),
        ("exports tester to java.base;", exposed.as_slice()),
        ("exports tester;", exposed.as_slice()),
        ("", internal.as_slice()),
    ] {
        fs::write(&path, format!("module example {{ {directive} }}"))?;
        let rows = findings(&engine, "Api", "warning").await?;
        assert_eq!(at(&rows, "unused"), expected, "{directive}");
    }
    Ok(())
}

#[tokio::test]
async fn service_implementations_include_all_providers_and_only_the_entry_signatures() -> Result<()>
{
    let (root, engine) = modular()?;
    fs::write(
        root.path().join("src/module-info.java"),
        "module example { uses services.Hook; provides services.Hook with services.Provider, services.Factory; }",
    )?;
    let dir = root.path().join("src/services");
    fs::create_dir_all(&dir)?;
    for (name, code) in [
        ("Hook", fixture!("ServiceHook")),
        ("Factory", fixture!("ServiceFactory")),
        ("Provider", fixture!("ServiceProvider")),
        ("Spare", fixture!("ServiceSpare")),
    ] {
        fs::write(dir.join(format!("{name}.java")), code)?;
    }
    for (name, expected, enabled) in [
        ("Factory", vec![(4, 24), (5, 24)], true),
        ("Provider", vec![(4, 12)], true),
        ("Spare", vec![(2, 14), (3, 24)], true),
        ("Hook", vec![(3, 10)], true),
        ("Factory", vec![(3, 24), (4, 24), (5, 24)], false),
        ("Provider", vec![(3, 12), (4, 12)], false),
    ] {
        if !enabled {
            let profiles = root.path().join(".idea/inspectionProfiles");
            fs::create_dir_all(&profiles)?;
            fs::write(
                profiles.join("Project_Default.xml"),
                r#"<profile>
                <inspection_tool class="unused" enabled="true" level="WARNING">
                <option name="ADD_EXPORTED_PACKAGES_AND_SERVICES_TO_ENTRIES" value="false"/>
                </inspection_tool></profile>"#,
            )?;
        }
        let value = engine.call(
            "lint_files",
            super::json!({"files":[format!("src/services/{name}.java")],"min_severity":"warning"}),
            Default::default(),
        ).await?;
        assert_eq!(
            at(value["items"][0]["problems"].as_array().unwrap(), "unused"),
            expected,
            "{name}, enabled={enabled}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn public_type_names_share_the_member_search_cost_limit() -> Result<()> {
    let (root, engine) = workspace(&[(
        "TenHits.java",
        "package tester;\npublic class TenHits {\n    public TenHits copy() {return this;}\n}",
    )])?;
    for n in 0..11 {
        fs::write(
            root.path().join(format!("src/tester/File{n}.java")),
            "package tester; // TenHits\n",
        )?;
    }
    let rows = findings(&engine, "TenHits", "warning").await?;
    assert_eq!(at(&rows, "unused"), [(3, 20)]);
    Ok(())
}

#[tokio::test]
async fn junit_and_testng_apply_distinct_class_visibility_and_method_rules() -> Result<()> {
    let (root, engine) = workspace(&[
        ("J4.java", fixture!("J4")),
        ("J5.java", fixture!("J5")),
        ("NestedHooks.java", fixture!("NestedHooks")),
        ("NG.java", fixture!("NG")),
        ("Tests.java", fixture!("Tests")),
        ("AnnotationOnly.java", fixture!("AnnotationOnly")),
    ])?;
    for (package, name, meta) in [
        ("org.junit", "Test", ""),
        ("org.testng.annotations", "Test", ""),
        ("org.junit.platform.commons.annotation", "Testable", ""),
        (
            "org.junit.jupiter.api",
            "Test",
            "@org.junit.platform.commons.annotation.Testable ",
        ),
        (
            "org.junit.jupiter.api",
            "TestTemplate",
            "@org.junit.platform.commons.annotation.Testable ",
        ),
        ("org.junit.jupiter.api", "Nested", ""),
        ("org.junit.jupiter.api", "BeforeEach", ""),
        ("org.junit.jupiter.api", "BeforeAll", ""),
        (
            "org.junit.jupiter.params",
            "ParameterizedTest",
            "@org.junit.jupiter.api.TestTemplate ",
        ),
    ] {
        let dir = root.path().join("src").join(package.replace('.', "/"));
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join(format!("{name}.java")),
            format!("package {package}; {meta}public @interface {name} {{}}"),
        )?;
    }
    for (file, expected) in [
        (
            "J4",
            vec![
                (5, 24),
                (6, 39),
                (7, 16),
                (8, 30),
                (9, 17),
                (11, 7),
                (12, 16),
                (13, 23),
                (14, 23),
                (14, 45),
                (15, 17),
            ],
        ),
        (
            "J5",
            vec![(5, 24), (6, 39), (8, 30), (9, 17), (14, 45), (15, 17)],
        ),
        (
            "NestedHooks",
            vec![
                (9, 28),
                (10, 27),
                (11, 14),
                (15, 14),
                (17, 11),
                (18, 20),
                (21, 20),
                (27, 14),
            ],
        ),
        (
            "NG",
            vec![
                (5, 24),
                (6, 39),
                (9, 17),
                (11, 7),
                (12, 16),
                (13, 23),
                (14, 23),
                (14, 45),
                (15, 17),
            ],
        ),
        ("Tests", vec![(14, 88), (15, 68), (17, 17), (23, 17)]),
        (
            "AnnotationOnly",
            vec![
                (6, 7),
                (7, 26),
                (9, 7),
                (10, 33),
                (15, 7),
                (16, 46),
                (18, 7),
                (19, 29),
            ],
        ),
    ] {
        let rows = findings(&engine, file, "warning").await?;
        assert_eq!(at(&rows, "unused"), expected, "{file}");
    }
    Ok(())
}

#[tokio::test]
async fn deprecated_members_keep_their_class_but_can_be_unused_in_private_scope() -> Result<()> {
    let (_root, engine) = workspace(&[("Deprecations.java", fixture!("Deprecations"))])?;
    let rows = findings(&engine, "Deprecations", "warning").await?;
    assert_eq!(
        at(&rows, "unused"),
        [(4, 18), (4, 31), (5, 17), (5, 33), (8, 30), (8, 50)]
    );
    Ok(())
}
