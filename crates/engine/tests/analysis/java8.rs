//! Verify both API availability and classfile compatibility across SDKs.
use anyhow::Result;
use rivo_core::Project;
use rivo_engine::{Config, Engine, Profile};
use rivo_toolchain::{commands, output_dir};
use serde_json::json;
use std::fs;

#[tokio::test]
async fn legacy_project_level_limits_java_and_kotlin_even_on_a_modern_host() -> Result<()> {
    if commands::java_home().is_none() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::create_dir(root.join(".idea"))?;
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><modules><module filepath="$PROJECT_DIR$/demo.iml"/></modules></project>"#,
    )?;
    let iml = root.join("demo.iml");
    fs::write(
        &iml,
        r#"<module><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_1_8"/></module>"#,
    )?;
    let java = root.join("Greeting.java");
    let source = "public class Greeting { public String text() { return java.util.Optional.of(\"hello\").get(); } }";
    fs::write(&java, source)?;
    let engine = Engine::new(
        &[root.to_owned()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let build = || {
        engine.call(
            "build_project",
            json!({"timeout":120000}),
            Default::default(),
        )
    };
    let classes = output_dir(&Project::open(root)?)?;
    let result = build().await?;
    assert_eq!(result["isSuccess"], true, "{result}");
    let class = fs::read(classes.join("Greeting.class"))?;
    assert_eq!(&class[6..8], &[0, 52]);
    fs::write(
        &java,
        source.replace(
            "java.util.Optional.of(\"hello\").get()",
            "java.util.List.of(\"hello\").get(0)",
        ),
    )?;
    let result = build().await?;
    assert_eq!(result["isSuccess"], false, "{result}");
    assert!(
        result["problems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["file"] == "Greeting.java"),
        "{result}"
    );
    assert_eq!(class, fs::read(classes.join("Greeting.class"))?);
    fs::write(&java, source)?;
    if commands::locate("kotlinc").is_some() {
        fs::write(
            root.join("Caller.kt"),
            "class Caller { fun say(): String = Greeting().text() }\n",
        )?;
        let result = build().await?;
        assert_eq!(result["isSuccess"], true, "{result}");
        assert_eq!(&fs::read(classes.join("Caller.class"))?[6..8], &[0, 52]);
        fs::write(
            root.join("Caller.kt"),
            "class Caller { fun say() = java.util.List.of(\"hello\") }\n",
        )?;
        let result = build().await?;
        assert_eq!(result["isSuccess"], false, "{result}");
        assert!(
            result["problems"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["file"] == "Caller.kt"),
            "{result}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn single_file_maven_rebuild_understands_legacy_source_target() -> Result<()> {
    if commands::java_home().is_none() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::write(
        root.join("pom.xml"),
        "<project><artifactId>demo</artifactId><properties><maven.compiler.source>1.8</maven.compiler.source><maven.compiler.target>1.8</maven.compiler.target></properties></project>",
    )?;
    fs::write(
        root.join("Sample.java"),
        "class Sample { Runnable r = () -> {}; }",
    )?;
    let engine = Engine::new(
        &[root.to_owned()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let result = engine
        .call(
            "build_project",
            json!({"filesToRebuild":["Sample.java"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["isSuccess"], true, "{result}");
    let class = fs::read(output_dir(&Project::open(root)?)?.join("Sample.class"))?;
    assert_eq!(&class[6..8], &[0, 52]);
    Ok(())
}

#[tokio::test]
async fn read_only_inspections_respect_legacy_language_features_and_scope() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("build.gradle"),
        "plugins { id 'java' }\nsourceCompatibility = JavaVersion.VERSION_1_8\n",
    )?;
    fs::write(
        dir.path().join("Modern.java"),
        r#"record Modern(String value) {
    static int test(int n) {
        var local = n + 1;
        return switch(local) { case 0 -> 1; default -> 2; };
    }
}
"#,
    )?;
    fs::write(
        dir.path().join("Old.java"),
        r#"import java.util.function.Function;
class Old {
    // record Keyword(String arg) {}
    String note = "var name = 1;";
    Function<String, Integer> size = String::length;
    Runnable task = () -> { };
    String check(int n) { switch(n) { case 1: return "1"; default: return "?"; } }
}
"#,
    )?;
    let engine = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Config::default()
        },
    )?;
    let problems = || {
        engine.call(
            "lint_files",
            json!({"files":["Modern.java","Old.java"],"min_severity":"error"}),
            Default::default(),
        )
    };
    let at8 = problems().await?;
    let rows = at8["items"][0]["problems"].as_array().unwrap();
    for (line, level) in [(1, 16), (3, 10), (4, 14)] {
        assert!(
            rows.iter().any(|p| p["line"] == line
                && p["description"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("Java {level}"))),
            "{at8}"
        );
    }
    assert_eq!(at8["items"][1]["problems"], json!([]), "{at8}");
    fs::write(
        dir.path().join("build.gradle"),
        "sourceCompatibility = JavaVersion.VERSION_17\n",
    )?;
    let at17 = problems().await?;
    assert_eq!(at17["items"][0]["problems"], json!([]), "{at17}");
    Ok(())
}

#[tokio::test]
async fn java_api_inspection_uses_platform_signatures_and_ignores_project_namesakes() -> Result<()>
{
    if !rivo_toolchain::jdk::tools_home().is_ok_and(|p| p.join("lib/ct.sym").is_file()) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("pom.xml"),
        "<project><artifactId>app</artifactId><properties><java.version>1.8</java.version></properties></project>",
    )?;
    fs::write(
        dir.path().join("Api.java"),
        r#"import java.util.List;
import java.net.http.HttpClient;
class Api {
    List<String> greeting() { return List.of("hello"); }
    boolean test(String name) { return name.isBlank(); }
    String legal(String name) { return name.trim(); }
    java.time.Instant now() { return java.time.Instant.now(); }
}
"#,
    )?;
    fs::write(
        dir.path().join("Local.java"),
        r#"class Local {
    static class List { static int of(int x) {return x;} }
    int f(){return List.of(0);}
}"#,
    )?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let result = engine
        .call(
            "get_file_problems",
            json!({"filePath":"Api.java"}),
            Default::default(),
        )
        .await?;
    let items = result["errors"].as_array().unwrap();
    for (line, text, min) in [
        (2, "HttpClient", 11),
        (4, "List.of", 9),
        (5, "String.isBlank", 11),
    ] {
        assert!(
            items.iter().any(|p| p["line"] == line
                && p["description"].as_str().unwrap().contains(text)
                && p["description"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("Java {min}"))),
            "{result}"
        );
    }
    assert_eq!(items.len(), 3, "{result}");
    let namesake = engine
        .call(
            "get_file_problems",
            json!({"filePath":"Local.java"}),
            Default::default(),
        )
        .await?;
    assert_eq!(namesake["errors"], json!([]), "{namesake}");
    Ok(())
}

#[tokio::test]
async fn static_and_wildcard_imports_follow_sdk_members_only_with_unambiguous_owners() -> Result<()>
{
    if !rivo_toolchain::jdk::tools_home().is_ok_and(|p| p.join("lib/ct.sym").is_file()) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("pom.xml"),
        "<project><artifactId>app</artifactId><properties><java.version>8</java.version></properties></project>",
    )?;
    fs::write(
        dir.path().join("Api.java"),
        r#"import java.util.*;
import static java.nio.file.Files.readString;
import java.nio.file.Path;
class Api {
    Object first(){return Map.of(1, 2);}
    Object second(){return java.util.Set.of(2);}
    Object third(){return List.copyOf(Collections.emptyList());}
    long valid(){return System.currentTimeMillis();}
}
"#,
    )?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let result = engine
        .call(
            "get_file_problems",
            json!({"filePath":"Api.java"}),
            Default::default(),
        )
        .await?;
    let items = result["errors"].as_array().unwrap();
    for (line, text) in [
        (2, "Files.readString"),
        (5, "Map.of"),
        (6, "Set.of"),
        (7, "List.copyOf"),
    ] {
        assert!(
            items
                .iter()
                .any(|p| p["line"] == line && p["description"].as_str().unwrap().contains(text)),
            "{result}"
        );
    }
    assert_eq!(items.len(), 4, "{result}");
    Ok(())
}

#[tokio::test]
async fn java8_overloads_check_argument_count_without_rejecting_original_apis() -> Result<()> {
    if !rivo_toolchain::jdk::tools_home().is_ok_and(|p| p.join("lib/ct.sym").is_file()) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("pom.xml"),
        "<project><artifactId>overloads</artifactId><properties><java.version>1.8</java.version></properties></project>",
    )?;
    fs::write(
        dir.path().join("Calls.java"),
        r#"import java.util.Optional;
import java.util.Arrays;
import java.util.stream.Stream;
class Calls {
    String invalid(Optional<String> opt) { return opt.orElseThrow(); }
    String valid(Optional<String> opt) { return opt.orElseThrow(IllegalStateException::new); }
    Object bounded(){return Stream.iterate(0, i -> i < 20, i -> i + 1);}
    Object infinite(){return Stream.iterate(0, i -> i + 1);}
    Object varargs(){return Arrays.asList("a","b","c");}
    Object empty(){return Arrays.asList();}
}"#,
    )?;
    let e = Engine::new(&[dir.path().to_path_buf()], Config::default())?;
    let out = e
        .call(
            "get_file_problems",
            json!({"filePath":"Calls.java"}),
            Default::default(),
        )
        .await?;
    let errors = out["errors"].as_array().unwrap();
    for (line, member, version) in [(5, "Optional.orElseThrow", 10), (7, "Stream.iterate", 9)] {
        assert!(
            errors.iter().any(|v| v["line"] == line
                && v["description"]
                    .as_str()
                    .is_some_and(|s| s.contains(member) && s.contains(&format!("Java {version}")))),
            "{out}"
        );
    }
    assert_eq!(errors.len(), 2, "{out}");
    Ok(())
}

#[tokio::test]
async fn sdk_factories_propagate_unambiguous_return_types_but_respect_source_shadows() -> Result<()>
{
    if !rivo_toolchain::jdk::tools_home().is_ok_and(|p| p.join("lib/ct.sym").is_file()) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("pom.xml"),
        "<project><artifactId>api</artifactId><properties><java.version>1.8</java.version></properties></project>",
    )?;
    fs::write(
        dir.path().join("Calls.java"),
        r#"import java.util.Optional;
import java.util.stream.Stream;
class Calls {
    boolean missing(){return Optional.of("x").isEmpty();}
    Object modern(){return Stream.of(1).filter(i->i>0).toList();}
    String valid(){return Optional.of("x").orElse("");}
    boolean local(){return Factory.of("x").isEmpty();}
}
class Factory {
    static Factory of(String text){return new Factory();}
    boolean isEmpty(){return true;}
}"#,
    )?;
    let e = Engine::new(&[dir.path().to_path_buf()], Config::default())?;
    let out = e
        .call(
            "get_file_problems",
            json!({"filePath":"Calls.java"}),
            Default::default(),
        )
        .await?;
    let errors = out["errors"].as_array().unwrap();
    for (line, name) in [(4, "Optional.isEmpty"), (5, "Stream.toList")] {
        assert!(
            errors
                .iter()
                .any(|err| err["line"] == line
                    && err["description"].as_str().unwrap().contains(name)),
            "{out}"
        );
    }
    assert_eq!(errors.len(), 2, "{out}");
    Ok(())
}

#[tokio::test]
async fn kotlin_java8_checks_explicit_jdk_apis_without_flagging_stdlib_extensions() -> Result<()> {
    if !rivo_toolchain::jdk::tools_home().is_ok_and(|p| p.join("lib/ct.sym").is_file()) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("pom.xml"),
        "<project><artifactId>kotlin</artifactId><properties><java.version>1.8</java.version></properties></project>",
    )?;
    fs::write(
        dir.path().join("Calls.kt"),
        r#"package app
import java.net.http.HttpClient
import java.nio.file.Files
import java.nio.file.Path
class Calls {
    fun list() = java.util.List.of("x")
    fun load(p: Path) = Files.readString(p)
    fun blank(s: String) = s.isBlank()
    fun valid(p: Path) = Files.readAllBytes(p)
    fun local() = listOf(1,2,3).toList()
}"#,
    )?;
    let e = Engine::new(&[dir.path().to_path_buf()], Config::default())?;
    let out = e
        .call(
            "get_file_problems",
            json!({"filePath":"Calls.kt"}),
            Default::default(),
        )
        .await?;
    let rows = out["errors"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["description"].as_str().unwrap().contains("requires Java"))
        .collect::<Vec<_>>();
    for (line, name) in [(2, "HttpClient"), (6, "List.of"), (7, "Files.readString")] {
        assert!(
            rows.iter()
                .any(|p| p["line"] == line && p["description"].as_str().unwrap().contains(name)),
            "{out}"
        );
    }
    assert_eq!(rows.len(), 3, "{out}");
    Ok(())
}

#[tokio::test]
async fn exact_jvm_argument_types_distinguish_charset_overloads_and_constructors() -> Result<()> {
    if !rivo_toolchain::jdk::tools_home().is_ok_and(|p| p.join("lib/ct.sym").is_file()) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("pom.xml"),
        "<project><artifactId>api</artifactId><properties><java.version>1.8</java.version></properties></project>",
    )?;
    fs::write(
        dir.path().join("CharsetCalls.java"),
        include_str!("../../../../tests/fixtures/jvm/CharsetCalls.java.txt"),
    )?;
    let e = Engine::new(&[dir.path().to_path_buf()], Config::default())?;
    let out = e
        .call(
            "get_file_problems",
            json!({"filePath":"CharsetCalls.java"}),
            Default::default(),
        )
        .await?;
    let rows = out["errors"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["description"].as_str().unwrap().contains("requires Java"))
        .collect::<Vec<_>>();
    for (line, name) in [(6, "ByteArrayOutputStream.toString"), (8, "PrintStream")] {
        assert!(
            rows.iter().any(|p| p["line"] == line
                && p["description"]
                    .as_str()
                    .is_some_and(|s| s.contains(name) && s.contains("Java 10"))),
            "{out}"
        );
    }
    assert_eq!(rows.len(), 2, "{out}");
    Ok(())
}

#[tokio::test]
async fn standalone_idea_language_level_limits_read_only_tools_and_the_compiler() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    fs::create_dir(root.join(".idea"))?;
    let settings = root.join(".idea/misc.xml");
    fs::write(
        &settings,
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_1_8" project-jdk-name="temurin-21"/></project>"#,
    )?;
    let source = root.join("Legacy.java");
    let old =
        "public class Legacy { int size(){return java.util.Collections.singletonList(1).size();} }";
    let modern = "public class Legacy { int size(){return java.util.List.of(1).size();} }";
    fs::write(&source, modern)?;
    let e = Engine::new(
        &[root.to_owned()],
        Config {
            enhanced: true,
            profile: Profile::Development,
            ..Config::default()
        },
    )?;
    let inspect = || {
        e.call(
            "get_file_problems",
            json!({"filePath":"Legacy.java","errorsOnly":true}),
            Default::default(),
        )
    };
    let doctor = || e.call("inspect_toolchains", json!({}), Default::default());
    let build = || {
        e.call(
            "build_project",
            json!({"timeout":90000}),
            Default::default(),
        )
    };
    assert_eq!(doctor().await?["build"]["javaTargets"], json!([8]));
    assert_eq!(inspect().await?["errors"].as_array().unwrap().len(), 1);
    if commands::java_home().is_some() {
        assert_eq!(build().await?["isSuccess"], false);
        fs::write(&source, old)?;
        assert_eq!(inspect().await?["errors"], json!([]));
        let result = build().await?;
        assert_eq!(result["isSuccess"], true, "{result}");
        let class = fs::read(output_dir(&Project::open(root)?)?.join("Legacy.class"))?;
        assert_eq!(&class[6..8], &[0, 52]);
    }
    fs::write(&source, modern)?;
    fs::write(
        &settings,
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17"/></project>"#,
    )?;
    assert_eq!(doctor().await?["build"]["javaTargets"], json!([17]));
    assert_eq!(inspect().await?["errors"], json!([]));
    Ok(())
}
