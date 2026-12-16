use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::fs;

#[tokio::test]
async fn formatter_respects_editorconfig_scopes_and_is_idempotent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    fs::create_dir(dir.path().join("src"))?;
    fs::write(
        dir.path().join(".editorconfig"),
        "root=true\n[*]\nindent_size=4\ninsert_final_newline = true\n[*.{java,kt}]\nindent_size=2\n",
    )?;
    let path = dir.path().join("src/C.java");
    fs::write(
        &path,
        "package app;\nimport java.util.Map;\nimport java.util.List;\nclass C{List<String> items;int f(int n){String s=\"a+b  {}\";/*keep*/if(n<2){return -1;}return n+1;}}",
    )?;
    let opts = json!({"files":["src/C.java","src/../src/C.java"],"optimizeImports":true});
    let diff = e
        .call("reformat_file", opts.clone(), Default::default())
        .await?;
    let text = fs::read_to_string(&path)?;
    assert!(diff.as_str().unwrap().contains("@@"), "{diff}");
    assert!(!text.contains("java.util.Map"));
    assert!(text.contains("  List<String> items;"), "{text}");
    assert!(
        text.contains("  int f(int n) {\n    String s = \"a+b  {}\";"),
        "{text}"
    );
    assert!(text.contains("/*keep*/"));
    assert!(text.contains("if (n < 2)"));
    assert!(text.contains("return -1;"));
    assert!(text.contains("return n + 1;"));
    assert!(text.ends_with("}\n"));
    assert_eq!(
        e.call("reformat_file", opts, Default::default()).await?,
        "ok"
    );
    Ok(())
}
#[tokio::test]
async fn optimize_only_never_formats_body_or_drops_static_or_nested_uses() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let body = "class X{   void f(){use(new Pool.Policy());} }\r\n";
    let path = dir.path().join("X.java");
    fs::write(
        &path,
        format!(
            "import lib.Pool;\r\nimport java.util.List;\r\nimport static lib.Api.use;\r\n{body}"
        ),
    )?;
    let args = json!({"files":["X.java"]});
    e.call("optimize_imports", args.clone(), Default::default())
        .await?;
    let text = fs::read_to_string(&path)?;
    assert!(text.ends_with(body));
    assert!(text.contains("import lib.Pool;\r\n"));
    assert!(text.contains("import static lib.Api.use;\r\n"));
    assert!(!text.contains("java.util.List"));
    assert_eq!(
        e.call("optimize_imports", args, Default::default()).await?,
        "ok"
    );
    let original = text;
    assert!(
        e.call(
            "reformat_file",
            json!({"files":["X.java","missing.java"]}),
            Default::default()
        )
        .await
        .is_err()
    );
    assert_eq!(fs::read_to_string(&path)?, original);
    Ok(())
}

#[tokio::test]
async fn crlf_comments_and_disabled_blocks_are_preserved() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let file = dir.path().join("Demo.java");
    let body = "// @formatter:off\r\n  int i=  1;\r\n    // @formatter:on";
    fs::write(
        &file,
        format!(
            "package demo;\r\nclass Demo\r\n{{\r\n{body}\r\n// 中文注释\r\n String a=\"b\"; // end\r\n}}\r\n"
        ),
    )?;
    let args = json!({"files":["Demo.java"]});
    e.call("reformat_file", args.clone(), Default::default())
        .await?;
    let source = fs::read_to_string(&file)?;
    assert!(source.contains(body), "{source:?}");
    assert!(
        source.contains("String a = \"b\"; // end\r\n"),
        "{source:?}"
    );
    assert!(!source.contains("\r\r"));
    assert_eq!(
        e.call("reformat_file", args, Default::default()).await?,
        "ok"
    );
    Ok(())
}

#[tokio::test]
async fn explicit_imports_that_disambiguate_names_or_annotate_varargs_survive() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let file = dir.path().join("X.java");
    fs::write(
        &file,
        "import java.lang.Record;\nimport other.*;\nimport api.Mark;\nclass X{Record data;void f(String @Mark ...xs){}}\n",
    )?;
    let args = json!({"files":["X.java"],"optimizeImports":true});
    e.call("reformat_file", args.clone(), Default::default())
        .await?;
    let source = fs::read_to_string(&file)?;
    assert!(source.contains("import api.Mark;"), "{source}");
    assert!(source.contains("import java.lang.Record;"), "{source}");
    assert!(source.contains("String @Mark ..."));
    assert_eq!(
        e.call("reformat_file", args, Default::default()).await?,
        "ok"
    );
    Ok(())
}

#[tokio::test]
async fn kotlin_annotation_and_json_preserve_literals_and_key_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let kt = dir.path().join("X.kt");
    let json = dir.path().join("x.json");
    fs::write(&kt, "@Roles([])\nfun test(n:Int):Int {return n+1}\n")?;
    fs::write(&json, r#"{"z":[{},[]],"a":1.2300,"a":"[\\"}"#)?;
    let args = json!({"files":["X.kt","x.json"]});
    e.call("reformat_file", args.clone(), Default::default())
        .await?;
    let source = fs::read_to_string(&kt)?;
    assert!(
        source.contains("@Roles([])\nfun test(n: Int): Int {\n    return n + 1\n}"),
        "{source:?}"
    );
    let formatted = fs::read_to_string(&json)?;
    assert!(
        formatted.contains("\"a\": 1.2300,\n  \"a\": \"[\\\\\""),
        "{formatted:?}"
    );
    assert_eq!(
        e.call("reformat_file", args, Default::default()).await?,
        "ok"
    );
    Ok(())
}
