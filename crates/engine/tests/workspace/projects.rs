use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::json;
use std::{fs, sync::Arc};

fn fixture(files: &[(&str, &str)]) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    for &(file, text) in files {
        let path = root.path().join(file);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, text)?;
    }
    let engine = Engine::new(
        &[root.path().to_owned()],
        Config {
            enhanced: true,
            ..Config::default()
        },
    )?;
    Ok((root, engine))
}

#[tokio::test]
async fn maven_reactor_inherits_versions_and_links_modules_without_running_build_scripts()
-> Result<()> {
    let (_tmp, e) = fixture(&[
        (
            "pom.xml",
            r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
            <groupId>net.demo</groupId><artifactId>root</artifactId><version>2</version>
            <properties><json.version>3.1</json.version><java.version>17</java.version></properties>
            <packaging>pom</packaging><modules><module>api</module><module>main</module></modules>
            <dependencyManagement><dependencies><dependency>
                <groupId>lib</groupId><artifactId>json</artifactId><version>${json.version}</version>
            </dependency></dependencies></dependencyManagement>
            <build><plugins><plugin><artifactId>compiler</artifactId><dependencies><dependency><groupId>ignore</groupId><artifactId>plugin</artifactId></dependency></dependencies></plugin></plugins></build>
        </project>"#,
        ),
        (
            "api/pom.xml",
            "<project><parent><groupId>net.demo</groupId><artifactId>root</artifactId><version>2</version></parent><artifactId>api</artifactId></project>",
        ),
        (
            "main/pom.xml",
            r#"<project><parent><groupId>net.demo</groupId><artifactId>root</artifactId><version>2</version></parent>
        <artifactId>app</artifactId><dependencies>
        <dependency><groupId>lib</groupId><artifactId>json</artifactId></dependency>
        <dependency><groupId>net.demo</groupId><artifactId>api</artifactId><version>${project.version}</version></dependency>
        </dependencies></project>"#,
        ),
        (
            "other/pom.xml",
            "<project><artifactId>not-imported</artifactId></project>",
        ),
    ])?;
    let modules = e
        .call("get_project_modules", json!({}), Default::default())
        .await?;
    assert_eq!(modules["modules"].as_array().unwrap().len(), 3);
    let deps = e
        .call("get_project_dependencies", json!({}), Default::default())
        .await?;
    assert_eq!(
        deps["dependencies"],
        json!([{"name":"lib:json","version":"3.1","dependencyType":"compile","source":"pom.xml"}])
    );
    let view = e
        .call(
            "analyze_dependencies",
            json!({"module":"app"}),
            Default::default(),
        )
        .await?;
    assert_eq!(view["modules"][0]["requires"], json!(["api"]));
    assert_eq!(view["modules"][0]["javaVersion"], "17");
    Ok(())
}

#[tokio::test]
async fn gradle_kotlin_dsl_groovy_and_version_catalog_resolve_without_execution() -> Result<()> {
    let (dir, e) = fixture(&[
        (
            "settings.gradle.kts",
            "rootProject.name = \"demo\"\ninclude(\":core\", \":web\")",
        ),
        (
            "gradle/libs.versions.toml",
            "[versions]\nlog=\"1.2\"\n[libraries]\nlog-api = { module = \"lib:log-api\", version.ref = \"log\" }\n",
        ),
        (
            "web/build.gradle.kts",
            r#"dependencies {
                implementation(project(":core"))
                implementation(libs.log.api)
                testImplementation("test:x:1.2.3")
                // implementation("ignored:test:5")
            }
            file("touched").writeText("must not happen")"#,
        ),
        (
            "core/build.gradle",
            "dependencies {\n api 'demo:json:1.0'\n}\n",
        ),
    ])?;
    let deps = e
        .call("get_project_dependencies", json!({}), Default::default())
        .await?;
    assert_eq!(deps["dependencies"].as_array().unwrap().len(), 3, "{deps}");
    assert!(
        deps["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["name"] == "lib:log-api" && d["version"] == "1.2")
    );
    let graph = e
        .call(
            "analyze_dependencies",
            json!({"module":"web"}),
            Default::default(),
        )
        .await?;
    assert_eq!(graph["modules"][0]["requires"], json!(["core"]));
    assert!(!dir.path().join("touched").exists());
    Ok(())
}

#[tokio::test]
async fn idea_modules_and_plain_projects_are_supported() -> Result<()> {
    let (_dir, e) = fixture(&[
        (
            ".idea/modules.xml",
            r#"<project><component><modules><module filepath="$PROJECT_DIR$/demo.iml"/></modules></component></project>"#,
        ),
        (
            "demo.iml",
            r#"<module type="JAVA_MODULE"><component><orderEntry type="library" name="example" level="project"/></component></module>"#,
        ),
    ])?;
    let modules = e
        .call("get_project_modules", json!({}), Default::default())
        .await?;
    assert_eq!(
        modules["modules"],
        json!([{"name":"demo","type":"JAVA_MODULE"}])
    );
    let deps = e
        .call("get_project_dependencies", json!({}), Default::default())
        .await?;
    assert_eq!(deps["dependencies"][0]["name"], "example");
    let (root, plain) = fixture(&[("Main.java", "class Main {}")])?;
    assert_eq!(
        plain
            .call("get_project_modules", json!({}), Default::default())
            .await?["modules"][0]["name"],
        root.path().file_name().unwrap().to_str().unwrap()
    );
    Ok(())
}

#[tokio::test]
async fn gradle_resolution_is_read_only_until_explicit_sync() -> Result<()> {
    let (tmp, engine) = fixture(&[
        ("settings.gradle", "rootProject.name='demo'\ninclude 'app'"),
        (
            "app/build.gradle",
            r#"plugins { id 'java' }
file('should-not-run').text='executed'
dependencies {
    implementation 'sample:api:1.0'
    runtimeOnly 'sample:driver:2'
    compileOnly 'sample:provided:3'
    testImplementation 'sample:test:4'
}"#,
        ),
    ])?;
    for (scope, mut want) in [
        ("compile", vec!["sample:api", "sample:provided"]),
        ("runtime", vec!["sample:api", "sample:driver"]),
        ("test", vec!["sample:api", "sample:driver", "sample:test"]),
    ] {
        let result = engine
            .call(
                "analyze_dependencies",
                json!({"module":"app","classpath":scope}),
                Default::default(),
            )
            .await?;
        assert_eq!(result["resolution"], "gradle-declarative", "{result}");
        assert_eq!(result["libraries"]["incomplete"], true);
        let mut names = result["libraries"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        names.sort();
        want.sort();
        assert_eq!(names, want);
    }
    assert!(!engine.exposed("sync_gradle_project"));
    assert!(
        engine
            .call("sync_gradle_project", json!({}), Default::default())
            .await
            .is_err()
    );
    let dev = Engine::new(
        &[tmp.path().to_owned()],
        Config {
            enhanced: true,
            profile: rivo_engine::Profile::Development,
            ..Default::default()
        },
    )?;
    assert!(dev.exposed("sync_gradle_project"));
    let strict = Engine::new(
        &[tmp.path().to_owned()],
        Config {
            profile: rivo_engine::Profile::Development,
            ..Default::default()
        },
    )?;
    assert!(!strict.exposed("sync_gradle_project"));
    assert!(!tmp.path().join("app/should-not-run").exists());
    Ok(())
}

#[tokio::test]
async fn gradle_inherits_root_conventions_and_prefers_explicit_release() -> Result<()> {
    let (_dir, engine) = fixture(&[
        (
            "settings.gradle.kts",
            r#"rootProject.name = "root"
include(":lib", ":app", ":integration")"#,
        ),
        (
            "build.gradle",
            r#"allprojects { group = 'demo' }
subprojects {
    java { sourceCompatibility = JavaVersion.VERSION_1_8 }
    dependencies { implementation 'example:common:1' }
}
dependencies { implementation 'example:root:2' }"#,
        ),
        (
            "app/build.gradle.kts",
            r#"java { toolchain { languageVersion.set(JavaLanguageVersion.of(21)) } }
tasks.withType<JavaCompile>().configureEach { options.release.set(8) }"#,
        ),
        (
            "integration/build.gradle",
            "java { sourceCompatibility = '17' }",
        ),
    ])?;
    let model = engine
        .call("analyze_dependencies", json!({}), Default::default())
        .await?;
    for (key, level) in [("lib", "1.8"), ("app", "8"), ("integration", "17")] {
        let module = model["modules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["name"] == key)
            .unwrap();
        assert_eq!(module["javaVersion"], level, "{module}");
        assert_eq!(module["group"], "demo");
        assert_eq!(module["dependencies"].as_array().unwrap().len(), 1);
        assert_eq!(module["dependencies"][0]["name"], "example:common");
    }
    assert!(model["modules"][0]["javaVersion"].is_null());
    assert_eq!(
        model["modules"][0]["dependencies"][0]["name"],
        "example:root"
    );
    Ok(())
}
