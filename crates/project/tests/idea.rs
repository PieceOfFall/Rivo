use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_project::ProjectModel;
use std::fs;

#[test]
fn idea_language_levels_respect_module_overrides_and_inheritance() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::open(dir.path())?;
    fs::create_dir(dir.path().join(".idea"))?;
    fs::write(
        dir.path().join(".idea/modules.xml"),
        r#"<project><modules><module filepath="$PROJECT_DIR$/app.iml"/><module filepath="$PROJECT_DIR$/lib.iml"/></modules></project>"#,
    )?;
    fs::write(
        dir.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_1_8" project-jdk-name="temurin-21"/></project>"#,
    )?;
    fs::write(
        dir.path().join("app.iml"),
        r#"<module><component name="NewModuleRootManager"/></module>"#,
    )?;
    fs::write(
        dir.path().join("lib.iml"),
        r#"<module><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17"/></module>"#,
    )?;
    let model = ProjectModel::discover(&p, &Budget::seconds(2))?;
    assert_eq!(model.by_name("app")?.java_version.as_deref(), Some("8"));
    assert_eq!(model.by_name("lib")?.java_version.as_deref(), Some("17"));
    Ok(())
}

#[test]
fn missing_module_files_still_use_explicit_project_level_and_maven_takes_precedence() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let p = Project::open(dir.path())?;
    let discover = || ProjectModel::discover(&p, &Budget::seconds(3));
    fs::create_dir(dir.path().join(".idea"))?;
    fs::write(
        dir.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_1_8"/></project>"#,
    )?;
    assert_eq!(discover()?.modules[0].java_version.as_deref(), Some("8"));
    fs::write(
        dir.path().join(".idea/modules.xml"),
        r#"<project><modules><module filepath="$PROJECT_DIR$/missing.iml"/></modules></project>"#,
    )?;
    let model = discover()?;
    assert_eq!(model.modules[0].java_version.as_deref(), Some("8"));
    assert!(model.warnings.iter().any(|s| s.contains("missing.iml")));
    fs::write(
        dir.path().join("pom.xml"),
        "<project><artifactId>app</artifactId><properties><maven.compiler.release>17</maven.compiler.release></properties></project>",
    )?;
    assert_eq!(discover()?.modules[0].java_version.as_deref(), Some("17"));
    Ok(())
}

#[test]
fn bytecode_targets_fall_back_per_module_without_overriding_explicit_sources() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::open(dir.path())?;
    let discover = || ProjectModel::discover(&p, &Budget::seconds(3));
    fs::create_dir(dir.path().join(".idea"))?;
    fs::write(
        dir.path().join(".idea/compiler.xml"),
        r#"<project><component name="CompilerConfiguration">
      <bytecodeTargetLevel target="1.8">
        <module name="app" target="17"/>
      </bytecodeTargetLevel>
    </component></project>"#,
    )?;
    assert_eq!(discover()?.modules[0].java_version.as_deref(), Some("8"));
    fs::write(
        dir.path().join(".idea/modules.xml"),
        r#"<project><modules>
      <module filepath="$PROJECT_DIR$/app.iml"/><module filepath="$PROJECT_DIR$/api.iml"/>
    </modules></project>"#,
    )?;
    for file in ["app.iml", "api.iml"] {
        fs::write(dir.path().join(file), "<module/>")?;
    }
    let model = discover()?;
    assert_eq!(model.by_name("app")?.java_version.as_deref(), Some("17"));
    assert_eq!(model.by_name("api")?.java_version.as_deref(), Some("8"));
    fs::write(
        dir.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_1_8"/></project>"#,
    )?;
    assert_eq!(
        discover()?.by_name("app")?.java_version.as_deref(),
        Some("8")
    );
    fs::write(
        dir.path().join("app.iml"),
        r#"<module><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_21"/></module>"#,
    )?;
    assert_eq!(
        discover()?.by_name("app")?.java_version.as_deref(),
        Some("21")
    );
    Ok(())
}

#[test]
fn explicit_roots_assign_owners_when_iml_files_share_the_same_parent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::open(dir.path())?;
    let meta = dir.path().join(".idea");
    fs::create_dir_all(meta.join("modules"))?;
    fs::write(
        meta.join("modules.xml"),
        r#"<project><modules>
        <module filepath="$PROJECT_DIR$/.idea/modules/api.iml"/>
        <module filepath="$PROJECT_DIR$/.idea/modules/client.iml"/>
    </modules></project>"#,
    )?;
    for (name, level) in [("api", "1_8"), ("client", "17")] {
        fs::write(
            meta.join("modules").join(format!("{name}.iml")),
            format!(
                r#"<module>
          <component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_{level}">
            <content url="file://$PROJECT_DIR$/{name}">
              <sourceFolder url="file://$MODULE_DIR$/../../{name}/code" isTestSource="false"/>
              <sourceFolder url="file://$PROJECT_DIR$/{name}/spec" isTestSource="true"/>
              <excludeFolder url="file://$PROJECT_DIR$/{name}/code/cache"/>
            </content>
          </component></module>"#
            ),
        )?;
    }
    let model = ProjectModel::discover(&p, &Budget::seconds(5))?;
    for (file, owner, test) in [
        ("api/code/One.java", "api", false),
        ("client/spec/Two.kt", "client", true),
    ] {
        let path = std::path::Path::new(file);
        let m = model.module_for(path).expect("IDEA source owner");
        assert_eq!(m.name, owner);
        assert_eq!(m.is_test_path(path), test);
    }
    assert!(
        model
            .module_for(std::path::Path::new("api/code/cache/Bad.java"))
            .is_none()
    );
    assert!(
        model
            .module_for(std::path::Path::new("unknown/Extra.java"))
            .is_none()
    );
    Ok(())
}
