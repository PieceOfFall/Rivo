use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::{fs, sync::Arc};

fn fixture() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join("src"))?;
    fs::write(dir.path().join("notes.txt"), "checked text")?;
    let e = Engine::new(
        &[dir.path().to_owned()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    Ok((dir, e))
}

#[tokio::test]
async fn create_file_diagnostics_distinguish_a_directory_from_a_non_directory_parent() -> Result<()>
{
    let (root, e) = fixture()?;
    let create = |path: &str| {
        e.call(
            "create_new_file",
            json!({"pathInProject":path,"text":"data"}),
            Default::default(),
        )
    };
    for path in ["src", "src/", "", "notes.txt"] {
        let message = create(path).await.unwrap_err().to_string();
        assert_eq!(
            message,
            format!("File already exists: {path}. Specify 'overwrite=true' to overwrite it")
        );
    }
    let file = rivo_core::canonical_path(&root.path().join("notes.txt"))?;
    let path = file.display();
    assert_eq!(
        create("notes.txt/child").await.unwrap_err().to_string(),
        format!(
            "Can't create file: {path}/child: Expected directory instead of file: file://{path}\n  basePath = {path}\n  relativePath = child"
        )
    );
    assert_eq!(fs::read_to_string(file)?, "checked text");
    Ok(())
}

#[tokio::test]
async fn optimize_rewrites_spacing_only_when_the_import_list_changes() -> Result<()> {
    let (root, e) = fixture()?;
    let file = root.path().join("src/Item.java");
    let body = "class Item{ List<String> names; }\n";
    let clean = format!("package sample;\nimport java.util.List;\n{body}");
    fs::write(&file, &clean)?;
    let call = |name: &'static str| {
        e.call(
            name,
            json!({"files":["src/Item.java","notes.txt"]}),
            Default::default(),
        )
    };
    assert_eq!(call("optimize_imports").await?, "ok");
    assert_eq!(fs::read_to_string(&file)?, clean);
    fs::write(
        &file,
        format!("package sample;\nimport java.util.List;\nimport java.time.Clock;\n{body}"),
    )?;
    let result = call("optimize_imports").await?;
    let diff = result.as_str().unwrap();
    assert!(!diff.ends_with('\n'));
    assert!(diff.contains("-import java.time.Clock;"));
    assert_eq!(
        fs::read_to_string(&file)?,
        format!("package sample;\n\nimport java.util.List;\n\n{body}")
    );
    assert_eq!(call("optimize_imports").await?, "ok");
    assert!(
        !call("reformat_file")
            .await?
            .as_str()
            .unwrap()
            .ends_with('\n')
    );
    assert_eq!(call("reformat_file").await?, "ok");
    assert_eq!(
        fs::read_to_string(root.path().join("notes.txt"))?,
        "checked text"
    );
    Ok(())
}

#[tokio::test]
async fn format_and_import_errors_validate_inputs_before_any_edit() -> Result<()> {
    let (root, e) = fixture()?;
    let file = root.path().join("src/Item.java");
    let src = "package sample;\nimport java.util.Map;\nclass Item{}\n";
    fs::write(&file, src)?;
    for tool in ["optimize_imports", "reformat_file"] {
        for (paths, expected) in [
            (json!([]), "files must contain at least one path"),
            (
                json!(["src/Item.java", "none.java"]),
                "File not found: none.java",
            ),
            (json!(["src"]), "Not a file: src"),
            (json!(["."]), "Not a file: ."),
        ] {
            let err = e
                .call(tool, json!({"files":paths}), Default::default())
                .await
                .unwrap_err();
            assert_eq!(format!("{err:#}"), expected);
            assert_eq!(fs::read_to_string(&file)?, src);
        }
    }
    e.call(
        "optimize_imports",
        json!({"files":["src/Item.java"]}),
        Default::default(),
    )
    .await?;
    assert_eq!(
        fs::read_to_string(&file)?,
        "package sample;\n\nclass Item{}\n"
    );
    Ok(())
}
