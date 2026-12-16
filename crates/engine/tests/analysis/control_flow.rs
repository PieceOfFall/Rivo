//! Java 8 errors through both public, read-only inspection tools.
use anyhow::{Result, ensure};
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::fs;

fn idea(root: &std::path::Path, level: &str) -> Result<()> {
    fs::create_dir(root.join(".idea"))?;
    fs::write(
        root.join(".idea/misc.xml"),
        format!(
            r#"<project><component name="ProjectRootManager" languageLevel="JDK_{level}"/></project>"#
        ),
    )?;
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><module filepath="$PROJECT_DIR$/sample.iml"/></project>"#,
    )?;
    fs::write(root.join("sample.iml"), r#"<module type="JAVA_MODULE"/>"#)?;
    Ok(())
}

async fn errors(body: &str) -> Result<Vec<Value>> {
    let root = tempfile::tempdir()?;
    let src = format!("class Check {{\n    {body}\n}}\n");
    fs::write(root.path().join("Check.java"), &src)?;
    idea(root.path(), "1_8")?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let report = engine
        .call(
            "get_file_problems",
            json!({"filePath":"Check.java","errorsOnly":true}),
            Default::default(),
        )
        .await?;
    let batch = engine
        .call(
            "lint_files",
            json!({"files":["Check.java"],"min_severity":"error"}),
            Default::default(),
        )
        .await?;
    let rows = report["errors"].as_array().unwrap();
    if rows.is_empty() {
        assert_eq!(batch["items"], json!([]), "{body}");
    } else {
        let findings = batch["items"][0]["problems"].as_array().unwrap();
        assert_eq!(findings.len(), rows.len(), "{body}");
        for (row, finding) in rows.iter().zip(findings) {
            assert_eq!(row["severity"], "ERROR");
            for key in ["line", "column", "severity", "description"] {
                assert_eq!(row[key], finding[key], "{body}");
            }
            assert_eq!(row["lineContent"], finding["lineText"]);
        }
    }
    Ok(rows.clone())
}

async fn expect(body: &str, needle: &str, message: &str) -> Result<()> {
    let issues = errors(body).await?;
    ensure!(
        issues.len() == 1,
        "Expected one diagnostic for {body}, got {issues:?}"
    );
    let issue = &issues[0];
    assert_eq!(issue["description"], message, "{body}");
    let before = &body[..body.rfind(needle).unwrap()];
    let line = before.bytes().filter(|&b| b == b'\n').count() + 2;
    let column =
        if line == 2 { 5 } else { 1 } + before.rsplit('\n').next().unwrap().encode_utf16().count();
    assert_eq!(issue["line"], line, "{body}");
    assert_eq!(issue["column"], column, "{body}");
    Ok(())
}

#[tokio::test]
async fn return_checks_are_scoped_to_the_enclosing_executable() -> Result<()> {
    for (body, at, message) in [
        (
            "int run(boolean b) {\n        if(b) return 2;\n    }",
            "}",
            "Missing return statement",
        ),
        ("String run() { return; }", "return", "Missing return value"),
        (
            "void run() { return 1; }",
            "return",
            "Cannot return a value from a method with void result type",
        ),
        (
            "Check() { return 1; }",
            "return",
            "Cannot return a value from a constructor",
        ),
        (
            "int run() { if(true) return 2; }",
            "}",
            "Missing return statement",
        ),
        (
            "int run(int v){switch(v){case 1:return 1;}}",
            "}",
            "Missing return statement",
        ),
        (
            "int run(){try {} finally {}}",
            "}",
            "Missing return statement",
        ),
    ] {
        expect(body, at, message).await?;
    }
    Ok(())
}

#[tokio::test]
async fn unreachable_code_and_jumps_use_first_statement_or_label_locations() -> Result<()> {
    for (body, at, message) in [
        (
            "void run() { return; int n=1; n++; }",
            "int n",
            "Unreachable statement",
        ),
        (
            "int run(boolean b) { if(b) return 1; else return 2; return 3; }",
            "return 3",
            "Unreachable statement",
        ),
        (
            "int run() { try {return 1;} finally {} return 2; }",
            "return 2",
            "Unreachable statement",
        ),
        (
            "void run(){ for(;;){} int n; }",
            "int n",
            "Unreachable statement",
        ),
        (
            "void run() { while(false) {} }",
            "false",
            "Loop condition is always false making the loop body unreachable",
        ),
        (
            "void run() { break; }",
            "break",
            "'break' outside of switch or loop",
        ),
        (
            "void run() { continue; }",
            "continue",
            "'continue' statement outside of loop",
        ),
        (
            "void run() { break absent; }",
            "absent",
            "Undefined label: 'absent'",
        ),
        (
            "void run(){ done: { continue done; }}",
            "continue",
            "'continue' target must be a loop label: 'done'",
        ),
        (
            "void run(int n){ if(n){} }",
            "n){}",
            "Incompatible types. Found: 'int', required: 'boolean'",
        ),
    ] {
        expect(body, at, message).await?;
    }
    Ok(())
}

#[tokio::test]
async fn legal_loop_switch_finally_and_inner_returns_do_not_report_errors() -> Result<()> {
    for body in [
        "int run(int n) { switch(n){ case 1: case 2: return 2; default: return n;} }",
        "int run(){try {} finally {return 0;}}",
        "int run(boolean b) { while(true){ if(b) break; return 1;} return 2; }",
        "int run(boolean b) { outer: for(;;){ while(b){break;} if(b) continue outer; } }",
        "int run(boolean b) { do { if(b) return 1; } while(true); }",
        "Runnable run(){ return new Runnable(){ public void run(){ return; } }; }",
        "Runnable run(){ return () -> { return; }; }",
        "void run(){ if (false) { int n = 1; } }",
        "void run() { again: while(true) { if(true) break again; } }",
    ] {
        let issues = errors(body).await?;
        assert!(issues.is_empty(), "{body} {issues:?}");
    }
    Ok(())
}

#[tokio::test]
async fn assignments_are_joined_at_reachable_edges_and_reads_use_utf16() -> Result<()> {
    let warning = "Variable 'n' might not have been initialized";
    for (body, key) in [
        ("int run() { int n; return n; }", "n;"),
        ("int run(boolean b) { int n; if(b) n=1; return n; }", "n;"),
        (
            "int run(boolean b) { int n; while(b){n=1;break;} return n; }",
            "n;",
        ),
        ("int run() { int n; n += 1; return n; }", "n +="),
        ("int run() { int n = n+1; return n; }", "n+1"),
        (
            "int run(boolean b){ int n; if (b && (n=2)>1){} return n; }",
            "n;",
        ),
        (
            "int run(int k){ int n; switch(k){case 1:n=2;break;} return n; }",
            "n;",
        ),
        (
            "int run(){ int n; try{n=3;}catch(Exception e){} return n; }",
            "n;",
        ),
    ] {
        expect(body, key, warning).await?;
    }
    expect(
        "int run(){String s=\"😀\"; int 次数; return 次数;}",
        "次数;",
        "Variable '次数' might not have been initialized",
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn final_writes_local_scopes_and_lambda_capture_are_checked() -> Result<()> {
    for (body, key, message) in [
        (
            "void run(final int a){ ++a; }",
            "a;",
            "Cannot assign a value to final variable 'a'",
        ),
        (
            "void run(){final int a=1; a=2;}",
            "a=2",
            "Cannot assign a value to final variable 'a'",
        ),
        (
            "void run(boolean b){ final int a; if(b)a=1; a=2;}",
            "a=2",
            "Variable 'a' might already have been assigned to",
        ),
        (
            "void run(boolean b){ final int a; while(b)a=1;}",
            "a=1",
            "Variable 'a' might be assigned in a loop",
        ),
        (
            "void run(int n){ if(n>0){int n=1;} }",
            "n=1",
            "Variable 'n' is already defined in the scope",
        ),
        (
            "void run(int n){ Runnable r = () -> { int n=0; }; }",
            "n=0",
            "Variable 'n' is already defined in the scope",
        ),
        (
            "void run(){ int x=1; Runnable r=()->System.out.println(x); x++; }",
            "x);",
            "Variable used in lambda expression should be final or effectively final",
        ),
        (
            "void run(){ int x=1; Object r=new Object(){ int n=x; }; x++; }",
            "x;",
            "Variable 'x' is accessed from within inner class, needs to be final or effectively final",
        ),
    ] {
        expect(body, key, message).await?;
    }
    let issues = errors("void run(int x, int x){}").await?;
    assert_eq!(issues.len(), 2, "{issues:?}");
    for (issue, col) in issues.iter().zip([18, 25]) {
        assert_eq!(
            issue["description"],
            "Variable 'x' is already defined in the scope"
        );
        assert_eq!(issue["column"], col);
    }
    Ok(())
}

#[tokio::test]
async fn guard_clauses_short_circuit_and_separate_lexical_scopes_are_respected() -> Result<()> {
    for body in [
        "int run(boolean b){ int n; if(b)return 1; else n=2; return n; }",
        "int run(boolean b){ final int n; if(b)n=1;else n=2;return n; }",
        "int run(boolean b){ int n; if(b && (n=1)>0)return n; return 0; }",
        "int run(){ int n; do { n=1; } while(false); return n; }",
        "int run(){ final int n; while(true){n=1; break;} return n; }",
        "int run(){ int n; try {} finally {n=1;} return n; }",
        "int run(int k){ int n; switch(k){case 1:n=2;break;default:n=3;}return n;}",
        "void run(boolean b){ if(b){int n=1;}else{int n=0;} }",
        "void run(){ final int[] n={1}; n[0]++; }",
        "void run(){ int n; n(); } void n(){}",
        "void run(){ int n; int x=this.n; } int n;",
        "void run(){for(int i=0;i<5;i++){final int n=i;} int i=0;}",
        "void run(String[] a){for(String s:a){System.out.println(s);} String s;}",
        "void run(){ int x=0; Object o=new Object(){int x; int get(){return x;}}; x++; }",
    ] {
        let issues = errors(body).await?;
        assert!(issues.is_empty(), "{body} {issues:?}");
    }
    Ok(())
}

#[tokio::test]
async fn loop_exit_condition_and_finally_apply_to_the_correct_transfers() -> Result<()> {
    for body in [
        "int run(boolean b){ int n; while(b || (n=1)==0){ b=false; } return n; }",
        "int run(boolean b){ int n; for(; b || (n=1)==0;){ b=false; } return n; }",
        "int run(){ int n; while(true){ try{break;}finally{n=2;} } return n; }",
        "int run(){ while(true){try{break;}finally{return 2;}} }",
        "int run(boolean b){ int n; while(true){ if(b){n=1; break;} try{break;}finally{n=2;} } return n; }",
    ] {
        let issues = errors(body).await?;
        assert!(issues.is_empty(), "{body} {issues:?}");
    }
    expect(
        "int run(boolean b){ int n; while(b || (n=1)==0){ break; } return n; }",
        "n;",
        "Variable 'n' might not have been initialized",
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn exhaustive_pattern_switch_has_no_unmatched_fallthrough() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Shape.java"),
        r#"sealed interface Shape permits Point, Line {
        static int size(Shape value) {
            switch (value) {
                case Point point -> { return 1; }
                case Line line -> { return 2; }
            }
        }
    }
    final class Point implements Shape {}
    final class Line implements Shape {}"#,
    )?;
    idea(root.path(), "21")?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let results = engine
        .call(
            "get_file_problems",
            json!({"filePath":"Shape.java","errorsOnly":true}),
            Default::default(),
        )
        .await?;
    assert_eq!(results["errors"], json!([]));
    Ok(())
}

#[tokio::test]
async fn java8_assertions_may_be_disabled_and_evaluate_the_detail_only_on_failure() -> Result<()> {
    for (body, anchor) in [
        ("int run(){ int n; assert n>0; return 1; }", "n>"),
        (
            "int run(boolean b){ int n; assert b : n;return 1; }",
            "n;return",
        ),
        ("int run(int v){ int n; assert (n=v)>0; return n; }", "n;"),
    ] {
        expect(body, anchor, "Variable 'n' might not have been initialized").await?;
    }
    expect(
        "int run(int v){final int n;assert (n=v)>0;n=0;return n;}",
        "n=0",
        "Variable 'n' might already have been assigned to",
    )
    .await?;
    assert!(
        errors("int run(int v){int n;assert (n=v)>0 : n;return 1;}")
            .await?
            .is_empty()
    );
    Ok(())
}
