//! Public behavior checked against a Java 8 IDEA MCP project.
use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

fn sample() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let project = tempfile::tempdir()?;
    let root = project.path();
    fs::create_dir_all(root.join("src/p"))?;
    fs::write(
        root.join("src/p/Greeter.java"),
        "package p;\n\nclass Greeter {}\n",
    )?;
    fs::write(
        root.join("src/p/Caller.java"),
        "package p;\nclass Caller {}\n",
    )?;
    fs::write(
        root.join("words.txt"),
        "🌏 Hello, Ada\nHello, Lin\nA [B] C\n",
    )?;
    let engine = Engine::new(&[root.to_owned()], Config::default())?;
    Ok((project, engine))
}

async fn invoke(e: &Arc<Engine>, name: &str, args: Value) -> Result<Value> {
    e.call(name, args, Default::default()).await
}

#[tokio::test]
async fn strict_search_distinguishes_missing_pattern_from_invalid_syntax() -> Result<()> {
    let (root, e) = sample()?;
    for p in ["[", "(", "*", "a{", "\\x"] {
        assert_eq!(
            invoke(&e, "search_regex", json!({"q":p})).await?,
            json!({"items":[]})
        );
    }
    for (name, expected) in [
        ("search_text", "Search text is empty"),
        ("search_regex", "Regex pattern is empty"),
        ("search_file", "Glob pattern is empty"),
        ("search_symbol", "Search query is empty"),
    ] {
        assert_eq!(
            invoke(&e, name, json!({"q":"  "}))
                .await
                .unwrap_err()
                .to_string(),
            expected
        );
    }
    let enhanced = Engine::new(
        &[root.path().to_owned()],
        Config {
            enhanced: true,
            ..Config::default()
        },
    )?;
    assert!(
        invoke(&enhanced, "search_regex", json!({"q":"["}))
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn regex_handles_java_patterns_and_utf16_ranges() -> Result<()> {
    let (_root, e) = sample()?;
    for (pattern, spans) in [
        (r"(?<=Hello, )Ada", vec![(1, 11, 14)]),
        (r"Hello(?!, Lin)", vec![(1, 4, 9)]),
        (r"(?=Hello)", vec![(1, 4, 4), (2, 1, 1)]),
        (r"(l)\1", vec![(1, 6, 8), (2, 3, 5)]),
        (r"\Q[B]\E", vec![(3, 3, 6)]),
        (r"^", vec![(1, 1, 1), (2, 1, 1), (3, 1, 1)]),
    ] {
        let result = invoke(
            &e,
            "search_regex",
            json!({"q":pattern,"paths":["words.txt"]}),
        )
        .await?;
        let expected=spans.iter().map(|(line,start,end)|json!({"filePath":"words.txt","startLine":line,"startColumn":start,"endLine":line,"endColumn":end})).collect::<Vec<_>>();
        assert_eq!(result, json!({"items":expected}), "{pattern}");
    }
    Ok(())
}

#[tokio::test]
async fn strict_blank_positions_return_empty_docs_without_hiding_invalid_paths() -> Result<()> {
    let (root, e) = sample()?;
    let pos = json!({"filePath":"src/p/Greeter.java","line":2,"column":1});
    for args in [
        pos.clone(),
        json!({"filePath":"words.txt","line":2,"column":1}),
    ] {
        assert_eq!(
            invoke(&e, "get_symbol_info", args).await?,
            json!({"documentation":""})
        );
    }
    for (path, line, message) in [
        ("missing.java", 1, "File not found: missing.java"),
        (
            "src/p/Greeter.java",
            0,
            "Line number is out of bounds of the document",
        ),
        (
            "src/p/Greeter.java",
            5,
            "Line number is out of bounds of the document",
        ),
    ] {
        assert_eq!(
            invoke(
                &e,
                "get_symbol_info",
                json!({"filePath":path,"line":line,"column":1})
            )
            .await
            .unwrap_err()
            .to_string(),
            message
        );
    }
    let enhanced = Engine::new(
        &[root.path().to_owned()],
        Config {
            enhanced: true,
            ..Config::default()
        },
    )?;
    assert!(invoke(&enhanced, "get_symbol_info", pos).await.is_err());
    Ok(())
}

#[tokio::test]
async fn literal_directory_filters_cover_direct_children_and_slashes_recurse() -> Result<()> {
    let (root, e) = sample()?;
    for (pattern, count) in [
        ("src", 0),
        ("p", 0),
        ("src/p", 2),
        ("./src/p", 2),
        ("src/p/", 2),
        ("src/", 2),
        ("src/*", 0),
        ("!src/p", 0),
        ("!src", 2),
        ("src/p/Caller.java", 1),
        ("Caller.java", 1),
    ] {
        let files = invoke(&e, "search_file", json!({"q":"*.java","paths":[pattern]})).await?;
        assert_eq!(files["items"].as_array().unwrap().len(), count, "{pattern}");
    }
    for (tool, q) in [
        ("search_text", "class "),
        ("search_regex", "class .+"),
        ("search_symbol", "Greeter"),
    ] {
        let hits = invoke(&e, tool, json!({"q":q,"paths":["src/p"]})).await?;
        assert!(!hits["items"].as_array().unwrap().is_empty(), "{tool}");
    }
    let path = root.path().join("src/p");
    let files = invoke(&e, "search_file", json!({"q":"*.java","paths":[path]})).await?;
    assert_eq!(files["items"].as_array().unwrap().len(), 2);
    for path in ["../outside", "/outside"] {
        assert!(
            invoke(&e, "search_file", json!({"q":"*.java","paths":[path]}))
                .await
                .is_err()
        );
    }
    Ok(())
}

#[tokio::test]
async fn strict_reads_and_directory_errors_match_the_protocol() -> Result<()> {
    let (root, e) = sample()?;
    for (path, start, limit, message) in [
        ("words.txt", 0, 3, "offset must be > 0"),
        ("words.txt", -2, 3, "offset must be > 0"),
        ("words.txt", 5, 3, "offset exceeds file length"),
        ("words.txt", 1, 0, "limit must be > 0"),
        ("words.txt", 1, -1, "limit must be > 0"),
        ("words.txt", 1, 5001, "limit must be <= 5000"),
        ("missing.txt", 0, 1, "offset must be > 0"),
        (
            "missing.txt",
            1,
            2,
            "File missing.txt doesn't exist or can't be opened",
        ),
        ("src", 1, 2, "File src is a directory"),
    ] {
        assert_eq!(
            invoke(
                &e,
                "read_file",
                json!({"file_path":path,"offset":start,"limit":limit})
            )
            .await
            .unwrap_err()
            .to_string(),
            message
        );
    }
    let canonical_root = rivo_core::canonical_path(root.path())?;
    for (path, why) in [
        ("missing", "No such directory"),
        ("words.txt", "Not a directory"),
    ] {
        let err = invoke(&e, "list_directory_tree", json!({"directoryPath":path}))
            .await
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("{why}: {}", canonical_root.join(path).display())
        );
    }
    assert_eq!(
        invoke(
            &e,
            "list_directory_tree",
            json!({"directoryPath":"src","maxDepth":-1})
        )
        .await?,
        json!({"traversedDirectory":"src","tree":"","errors":[]})
    );
    Ok(())
}

#[tokio::test]
async fn strict_regex_uses_java_character_classes_and_terminal_line_rules() -> Result<()> {
    let (dir, e) = sample()?;
    fs::write(dir.path().join("mix.txt"), "Hello\n你好 🌏\n８９\n")?;
    for (q, expected) in [
        (r"\w+", vec![(1, 1, 6)]),
        (r"\b", vec![(1, 1, 1), (1, 6, 6)]),
        (r"\d+", vec![]),
        (r"(?U)\d+", vec![(3, 1, 3)]),
        (r"(?U)\w+", vec![(1, 1, 6), (2, 1, 3), (3, 1, 3)]),
        (r"(?U:\w+)", vec![(1, 1, 6), (2, 1, 3), (3, 1, 3)]),
        (r"[\w]+", vec![(1, 1, 6)]),
        (r"$", vec![(1, 6, 6), (2, 6, 6), (3, 3, 3)]),
        (r"\Z", vec![(3, 3, 3)]),
        (r"\z", vec![(4, 1, 1)]),
        (r"\h", vec![(2, 3, 4)]),
    ] {
        let result = invoke(&e, "search_regex", json!({"q":q,"paths":["mix.txt"]})).await?;
        let locations = result["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["startLine"].as_u64().unwrap(),
                    m["startColumn"].as_u64().unwrap(),
                    m["endColumn"].as_u64().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(locations, expected, "{q}");
    }
    let extended = Engine::new(
        &[dir.path().into()],
        Config {
            enhanced: true,
            ..Config::default()
        },
    )?;
    let native = invoke(
        &extended,
        "search_regex",
        json!({"q":r"\w+","paths":["mix.txt"]}),
    )
    .await?;
    assert_eq!(native["items"].as_array().unwrap().len(), 3);
    Ok(())
}

#[tokio::test]
async fn plain_text_files_have_no_language_inspections_but_binary_files_stay_rejected() -> Result<()>
{
    let (dir, e) = sample()?;
    fs::write(dir.path().join("blob.txt"), b"abc\0def")?;
    assert_eq!(
        invoke(
            &e,
            "get_file_problems",
            json!({"filePath":"words.txt","errorsOnly":false})
        )
        .await?,
        json!({"filePath":"words.txt","errors":[]})
    );
    assert_eq!(
        invoke(&e, "lint_files", json!({"files":["words.txt"]})).await?,
        json!({"items":[]})
    );
    assert!(
        invoke(&e, "get_file_problems", json!({"filePath":"blob.txt"}))
            .await
            .is_err()
    );
    Ok(())
}
