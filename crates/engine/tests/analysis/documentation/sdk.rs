//! Read-only SDK navigation on a Java 8 surface with an attached src.zip.
use super::{Arc, Config, Engine, Result, Value, fs, json};
use anyhow::Context;

const SOURCE: &str = r#"package sample;
import java.util.List;
import java.util.ArrayList;
import java.util.Map;
import java.util.Collections;
import static java.util.Collections.sort;
class App {
    void example(List<String> words, Map.Entry<String, Integer> e, String s) throws java.io.IOException {
        ArrayList<String> names = new ArrayList<>();
        List<String> copy = new ArrayList<>(words);
        System.out.println(s);
        words.stream();
        e.getKey();
        String head = words.get(0);
        Collections.reverse(words);
        Collections.sort(words);
        sort(words);
        String value = s.substring(1, 3);
        Object base = new Object();
        java.util.stream.Stream<String> stream = words.stream();
        java.util.function.Function<String,String> converted = String::trim;
        java.io.Closeable io = null;
        io.close();
    }
}
"#;

fn sdk() -> Result<Option<(tempfile::TempDir, Arc<Engine>)>> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(None);
    };
    if !home.join("src.zip").is_file() && !home.join("lib/src.zip").is_file() {
        return Ok(None);
    }
    let root = tempfile::tempdir()?;
    fs::create_dir(root.path().join(".idea"))?;
    fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_1_8" project-jdk-name="temurin8" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    fs::write(root.path().join("App.java"), SOURCE)?;
    let engine = Engine::new(&[root.path().to_owned()], Config::default())?;
    Ok(Some((root, engine)))
}

async fn at(e: &Arc<Engine>, line: usize, needle: &str) -> Result<Value> {
    let row = SOURCE.lines().nth(line - 1).unwrap();
    let column = row.rfind(needle).context("No matching reference")? + 1;
    e.call(
        "get_symbol_info",
        json!({"filePath":"App.java","line":line,"column":column}),
        Default::default(),
    )
    .await
}

#[tokio::test]
async fn java_library_calls_resolve_through_fields_inner_classes_and_inherited_interfaces()
-> Result<()> {
    let Some((_root, e)) = sdk()? else {
        return Ok(());
    };
    for (line, name, owner) in [
        (11, "println", "io/PrintStream"),
        (8, "Entry", "util/Map"),
        (13, "getKey", "util/Map"),
        (12, "stream", "util/Collection"),
        (15, "reverse", "util/Collections"),
        (16, "sort", "util/Collections"),
        (17, "sort", "util/Collections"),
    ] {
        let report = at(&e, line, name).await?;
        let sym = &report["symbolInfo"];
        assert_eq!(sym["name"], name, "line {line} {report}");
        assert!(
            sym["declarationFile"]
                .as_str()
                .unwrap()
                .ends_with(&format!("java/{owner}.java")),
            "{sym}"
        );
        let text = sym["declarationText"].as_str().unwrap();
        if name == "println" {
            assert!(text.contains("println(String"), "{text}");
        }
        if name == "sort" {
            assert!(!text.contains("Comparator<? super T>"), "{text}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn java_sdk_paths_are_relative_readable_and_match_the_overload_line() -> Result<()> {
    let Some((_root, e)) = sdk()? else {
        return Ok(());
    };
    let report = at(&e, 18, "substring").await?;
    let sym = &report["symbolInfo"];
    let path = sym["declarationFile"].as_str().unwrap();
    assert!(
        !path.starts_with("jar:") && !std::path::Path::new(path).is_absolute(),
        "{path}"
    );
    assert!(path.ends_with("java/lang/String.java"), "{path}");
    let line = sym["declarationLine"].as_u64().unwrap();
    let read = e
        .call(
            "read_file",
            json!({"file_path":path,"offset":line,"limit":2}),
            Default::default(),
        )
        .await?;
    let text = read.as_str().unwrap();
    assert!(
        text.contains("substring(int") && text.contains(", int"),
        "{text}"
    );
    Ok(())
}

#[tokio::test]
async fn constructor_documentation_uses_the_type_location_and_the_selected_parameter_list()
-> Result<()> {
    let Some((_root, e)) = sdk()? else {
        return Ok(());
    };
    let class = at(&e, 3, "ArrayList").await?;
    let empty = at(&e, 9, "ArrayList").await?;
    let copy = at(&e, 10, "ArrayList").await?;
    for ctor in [&empty, &copy] {
        assert_eq!(ctor["symbolInfo"], class["symbolInfo"]);
    }
    let no_args = empty["documentation"].as_str().unwrap();
    let accepts = copy["documentation"].as_str().unwrap();
    assert!(no_args.contains("ArrayList()"), "{no_args}");
    assert!(
        accepts.contains("ArrayList(")
            && accepts.contains("Collection")
            && !accepts.contains("ArrayList()"),
        "{accepts}"
    );
    Ok(())
}

#[tokio::test]
async fn an_implicit_java8_constructor_has_a_class_location_and_independent_documentation()
-> Result<()> {
    let Some((_root, e)) = sdk()? else {
        return Ok(());
    };
    let response = at(&e, 19, "Object").await?;
    let path = response["symbolInfo"]["declarationFile"].as_str().unwrap();
    assert!(
        path.ends_with("/java/lang/Object.java") && !path.starts_with("jar:"),
        "{path}"
    );
    let doc = response["documentation"].as_str().unwrap();
    assert!(
        doc.contains("Object()") && doc.contains("psi_element://java.lang.Object"),
        "{doc}"
    );
    Ok(())
}

#[tokio::test]
async fn sdk_docs_have_real_parameter_names_sections_and_method_contracts() -> Result<()> {
    let Some((_root, e)) = sdk()? else {
        return Ok(());
    };
    let response = at(&e, 14, "get").await?;
    let doc = response["documentation"].as_str().unwrap();
    for snippet in [
        "psi_element://java.util.List",
        "@Range(",
        "psi_element://java.lang.Integer#MAX_VALUE",
        "Params:",
        "Returns:",
        "Throws:",
        "psi_element://java.lang.IndexOutOfBoundsException",
    ] {
        assert!(doc.contains(snippet), "missing {snippet} in {doc}");
    }
    Ok(())
}

#[tokio::test]
async fn java8_documentation_inherits_generic_descriptions_and_links() -> Result<()> {
    let Some((_root, engine)) = sdk()? else {
        return Ok(());
    };
    if rivo_toolchain::jdk::java_home().and_then(|home| rivo_toolchain::jdk::major(&home))
        != Some(8)
    {
        return Ok(());
    }
    for (line, needle, fragment) in [
        (3, "ArrayList", "Type parameters:"),
        (
            20,
            "Stream",
            "psi_element://java.util.stream.BaseStream#iterator()",
        ),
        (
            23,
            "close",
            "[\u{60}IOException\u{60}](psi_element://java.io.IOException)",
        ),
        (21, "converted", "psi_element://java.lang.String), "),
    ] {
        let report = at(&engine, line, needle).await?;
        let doc = report["documentation"].as_str().unwrap();
        assert!(doc.contains(fragment), "missing {fragment} at {line}");
    }
    Ok(())
}

#[tokio::test]
async fn java8_api_level_restricts_navigation_when_the_tools_sdk_is_newer() -> Result<()> {
    let Some((root, engine)) = sdk()? else {
        return Ok(());
    };
    let code = r#"import java.net.http.HttpClient;
import java.util.List;
class Api {
    void run(String title) {
        title.isEmpty();
        title.isBlank();
        List.of(title);
        java.time.LocalDate day = java.time.LocalDate.EPOCH;
        java.util.Optional.empty().orElseThrow();
        Integer.parseInt(title, 0, 1, 10);
        new java.io.FileReader(title, java.nio.charset.StandardCharsets.UTF_8);
    }
}
"#;
    fs::write(root.path().join("Api.java"), code)?;
    for (line, key) in [
        (5, "isEmpty"),
        (6, "isBlank"),
        (7, "of"),
        (1, "HttpClient"),
        (8, "EPOCH"),
        (9, "orElseThrow"),
        (10, "parseInt"),
        (11, "FileReader"),
    ] {
        let column = code.lines().nth(line - 1).unwrap().find(key).unwrap() + 1;
        let report = engine
            .call(
                "get_symbol_info",
                json!({"filePath":"Api.java","line":line,"column":column}),
                Default::default(),
            )
            .await?;
        if key == "isEmpty" {
            assert_eq!(report["symbolInfo"]["name"], key);
        } else {
            assert_eq!(
                report["symbolInfo"],
                Value::Null,
                "Java 8 target leaked {key} from the host SDK"
            );
            assert_eq!(
                report["documentation"], "",
                "Java 8 target leaked {key} documentation"
            );
        }
    }
    Ok(())
}
