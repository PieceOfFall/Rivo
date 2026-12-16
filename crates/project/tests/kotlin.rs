use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_project::ProjectModel;
use serde_json::json;
use std::fs;

#[test]
fn conversion_requires_a_real_module_kotlin_plugin_not_a_commented_id() -> Result<()> {
    for (file, script, expected) in [
        (
            "build.gradle.kts",
            "plugins { kotlin(\"jvm\") version \"2.5.0\" }\n",
            true,
        ),
        (
            "build.gradle",
            "plugins { id 'org.jetbrains.kotlin.jvm' version '2.3.0' }\n",
            true,
        ),
        (
            "build.gradle",
            "plugins { id 'java' }\n// id 'org.jetbrains.kotlin.jvm'\n",
            false,
        ),
        (
            "build.gradle.kts",
            "plugins { kotlin(\"jvm\") version \"2.5.0\" apply false }\n",
            false,
        ),
        (
            "pom.xml",
            "<project><artifactId>app</artifactId><build><plugins><plugin><groupId>org.jetbrains.kotlin</groupId><artifactId>kotlin-maven-plugin</artifactId></plugin></plugins></build></project>",
            true,
        ),
    ] {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join(file), script)?;
        let project = Project::open(dir.path())?;
        let model = ProjectModel::discover(&project, &Budget::seconds(2))?;
        assert_eq!(
            json!(model.modules[0])["kotlinConfigured"],
            expected,
            "{script}"
        );
    }
    Ok(())
}
