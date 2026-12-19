//! Value lifetimes through the public Java 8 lint interface.
use super::{findings, workspace};
use anyhow::{Result, ensure};
use serde_json::Value;

fn source(body: &str) -> String {
    format!(
        "package tester; public class Life {{\npublic static void main(String[] args) {{run(args);}}\nstatic int run(String[] args){{\n{body}\n}}\n}}"
    )
}

async fn warnings(body: &str) -> Result<Vec<Value>> {
    let (_root, engine) = workspace(&[("Life.java", &source(body))])?;
    let mut rows = findings(&engine, "Life", "warning").await?;
    ensure!(
        !rows.iter().any(|v| v["severity"] == "ERROR"),
        "{body}: {rows:?}"
    );
    rows.retain(|v| {
        matches!(
            v["inspectionId"].as_str(),
            Some(
                "unused"
                    | "UnnecessaryLocalVariable"
                    | "UnusedAssignment"
                    | "ParameterCanBeLocal"
                    | "SillyAssignment"
                    | "DataFlowIssue"
                    | "ConstantValue"
            )
        )
    });
    Ok(rows)
}

async fn check(body: &str, expected: &[(&str, &str)]) -> Result<()> {
    let rows = warnings(body).await?;
    let got: Vec<_> = rows
        .iter()
        .map(|v| {
            (
                v["inspectionId"].as_str().unwrap(),
                v["description"].as_str().unwrap(),
            )
        })
        .collect();
    ensure!(
        got == expected,
        "{body}: expected {expected:?}, received {got:?}"
    );
    Ok(())
}

const LOCAL: &str = "UnnecessaryLocalVariable";
const DEAD: &str = "UnusedAssignment";

#[tokio::test]
async fn java8_inline_hint_requires_a_direct_consumer_or_an_unchanged_alias() -> Result<()> {
    for body in [
        "int n=args.length; return n;",
        "final int n=args.length; /* explain */ return (n);",
        "java.util.function.IntSupplier f=()->{ int n=args.length; return n; };return f.getAsInt();",
        "RuntimeException n=new RuntimeException(args[0]); throw n;",
        "String[] n=args; return n.length;",
        "String[] n=args; java.util.function.IntSupplier f=()->n.length;return f.getAsInt();",
        "{int n=0; System.out.print(n);} int n=args.length; return n;",
    ] {
        check(body, &[(LOCAL, "Local variable 'n' is redundant")]).await?;
    }
    for body in [
        "int n=args.length; return n+1;",
        "int n=args.length; System.nanoTime(); return n;",
        "int n; n=args.length; return n;",
        "int n=args.length; return n+n;",
        "String s=args[0];String t=s;s=args[1];return s.length()+t.length();",
        "int n=args.length; n=n+1; return n;",
        "int n=args.length; java.util.function.IntSupplier f=()->n; return f.getAsInt();",
    ] {
        check(body, &[]).await?;
    }
    check(
        "String s=args[0];String t=s;return t.length();",
        &[
            (LOCAL, "Local variable 's' is redundant"),
            (LOCAL, "Local variable 't' is redundant"),
        ],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn java8_only_definitions_overwritten_on_every_read_path_are_dead() -> Result<()> {
    for body in [
        "int n=0; if(args.length>0)n=1;else n=2; return n;",
        "int n=0; if(args.length>0)n=1;else return 2; return n;",
        "int n=0; try{n=args.length;}catch(RuntimeException ex){return 0;}return n;",
        "int n=0; switch(args.length){case 1:n=1;break;default:n=2;} return n;",
    ] {
        check(body, &[(DEAD, "Variable 'n' initializer '0' is redundant")]).await?;
    }
    for body in [
        "int n=0; if(args.length>0)n=1; return n;",
        "int n=0; if(args.length>0)return n; n=1;return n;",
        "int n=0; try{n=args.length;}catch(RuntimeException ex){return n;}return n;",
        "int n=0; try{n=args.length;}finally{System.out.print(n);}return n;",
        "int n=0; for(String s:args)n+=s.length();return n;",
        "int n=0; while(n<args.length)n++;return 0;",
        "int n=args.length; Runnable r=new Runnable(){public void run(){System.out.print(n);}}; r.run();return 1;",
    ] {
        check(body, &[]).await?;
    }
    for body in [
        "int n=0; if(args.length>0)n=1; n=2;return n;",
        "int n=0; try{n=1;}finally{n=args.length;}return n;",
    ] {
        check(
            body,
            &[
                (DEAD, "Variable 'n' initializer '0' is redundant"),
                (DEAD, "The value '1' assigned to 'n' is never used"),
            ],
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn java8_updates_distinguish_consumed_results_from_reassigned_storage() -> Result<()> {
    let unused = ("unused", "Variable 'n' is assigned but never accessed");
    check(
        "int n; n=args.length; return 0;",
        &[
            unused,
            (
                DEAD,
                "The value 'args.length' assigned to 'n' is never used",
            ),
        ],
    )
    .await?;
    check(
        "int n=0;return n=args.length;",
        &[
            unused,
            (
                DEAD,
                "The value 'args.length' assigned to 'n' is never used",
            ),
        ],
    )
    .await?;
    check(
        "int n=args.length; n++; return 0;",
        &[unused, (DEAD, "The value changed at 'n++' is never used")],
    )
    .await?;
    check(
        "int n=args.length;return n++;",
        &[(DEAD, "The value changed at 'n++' is never used")],
    )
    .await?;
    check("int n=args.length; ++n; return 0;", &[unused]).await?;
    check("int n=args.length; return ++n;", &[]).await?;
    check(
        "int n=args.length;n+=1;return 0;",
        &[
            unused,
            (DEAD, "The value '1' assigned to 'n' is never used"),
        ],
    )
    .await?;
    check(
        "int n=args.length;n=n;return n;",
        &[
            (
                "DataFlowIssue",
                "Variable is already assigned to this value",
            ),
            ("SillyAssignment", "Variable 'n' is assigned to itself"),
        ],
    )
    .await?;
    check(
        "args=new String[1]; return args.length;",
        &[(
            "ParameterCanBeLocal",
            "Parameter can be converted to a local variable",
        )],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn local_inspections_keep_lexical_bindings_locations_and_suppressions() -> Result<()> {
    check(
        "{int n=1;} int n=args.length; return n+1;",
        &[("unused", "Variable 'n' is never used")],
    )
    .await?;
    check(
        "@SuppressWarnings(\"unused\") int n=0; n=1;return args.length;",
        &[(DEAD, "The value '1' assigned to 'n' is never used")],
    )
    .await?;
    for body in [
        "@SuppressWarnings(\"UnusedAssignment\") int n=0; n=args.length;return n;",
        "//noinspection UnnecessaryLocalVariable\nint n=args.length; return n;",
        "@SuppressWarnings(\"UnnecessaryLocalVariable\") int n=args.length; return n;",
        "@SuppressWarnings(\"unused\") int n=0;return args.length;",
    ] {
        check(body, &[]).await?;
    }
    let body = "/*😀*/ int 总数=0; 总数=args.length; return 总数;";
    let rows = warnings(body).await?;
    ensure!(rows.len() == 1, "{rows:?}");
    assert_eq!(rows[0]["line"], 4);
    assert_eq!(
        rows[0]["column"],
        body.split_once('0').unwrap().0.encode_utf16().count() + 1
    );
    assert_eq!(
        rows[0]["description"],
        "Variable '总数' initializer '0' is redundant"
    );
    Ok(())
}

#[tokio::test]
async fn parameter_and_local_suppression_respects_method_and_profile_scope() -> Result<()> {
    let mut code = source("int localOnly=0; int n=0; n=args.length; return n;");
    code = code.replace(
        "static int run",
        "@SuppressWarnings(\"unused\") static int run",
    );
    let (root, e) = workspace(&[("Life.java", &code)])?;
    let rows = findings(&e, "Life", "warning").await?;
    ensure!(
        rows.len() == 1 && rows[0]["inspectionId"] == DEAD,
        "{rows:?}"
    );
    let dir = root.path().join(".idea/inspectionProfiles");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("Project_Default.xml"),
        r#"<profile><inspection_tool class="UnusedAssignment" enabled="true" level="ERROR"/></profile>"#,
    )?;
    let promoted = findings(&e, "Life", "error").await?;
    ensure!(
        promoted.len() == 1
            && promoted[0]["inspectionId"] == DEAD
            && promoted[0]["severity"] == "ERROR",
        "{promoted:?}"
    );
    std::fs::write(
        dir.join("Project_Default.xml"),
        r#"<profile><inspection_tool class="UnusedAssignment" enabled="false"/></profile>"#,
    )?;
    assert!(findings(&e, "Life", "warning").await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn reference_identity_survives_copies_but_not_conflicting_bindings() -> Result<()> {
    for (op, result) in [("==", "true"), ("!=", "false")] {
        let body = format!("String[] all=args;return all{op}args?1:0;");
        let rows = warnings(&body).await?;
        let description = format!("Condition 'all{op}args' is always '{result}'");
        ensure!(
            rows.iter()
                .any(|v| v["inspectionId"] == "ConstantValue" && v["description"] == description),
            "{body}: {rows:?}"
        );
    }
    for body in [
        "String[] a=args; if(args.length>1)a=new String[0];return args==a?0:1;",
        "String[] a=args; args=new String[0];return args==a?0:1;",
        "double n=args.length; double m=n;return n==m?1:0;",
    ] {
        let rows = warnings(body).await?;
        ensure!(
            !rows.iter().any(|v| v["inspectionId"] == "ConstantValue"),
            "{body}: {rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn nullability_annotations_do_not_make_a_method_a_framework_entrypoint() -> Result<()> {
    let code = source("return null;").replace(
        "static int run",
        "static @org.jspecify.annotations.NonNull String run",
    );
    let (_root, e) = workspace(&[("Life.java", &code)])?;
    let rows = findings(&e, "Life", "warning").await?;
    ensure!(
        rows.iter().any(|v| v["inspectionId"] == "unused"
            && v["description"] == "Parameter 'args' is never used"),
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn java8_case_constants_and_both_assertion_operands_are_reads() -> Result<()> {
    for body in [
        "final int EMPTY=0;switch(args.length){case EMPTY:return 1;default:return 2;}",
        "int n=args.length; assert n>0;return 1;",
        "int n=args.length; assert args.length>0 : n;return 1;",
        "int n=2; assert (n=args.length)>0; return n;",
        "int n=args.length;try{n=1;System.nanoTime();n=2;}catch(RuntimeException ex){return n;}return n;",
    ] {
        check(body, &[]).await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_yield_reads_its_operand_and_transfers_to_the_enclosing_switch_expression() -> Result<()>
{
    let code = source(
        "int n; int result=switch(args.length){case 0 -> {n=1;yield n;} default -> {n=2;int m=n+1;yield m+2;}};return result+n;",
    )
    .replace("{run(args);}", "{System.out.println(run(args));}");
    let (root, engine) = workspace(&[("Life.java", &code)])?;
    std::fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_21"/></project>"#,
    )?;
    let rows = findings(&engine, "Life", "warning").await?;
    ensure!(rows.is_empty(), "{code}: {rows:?}");
    Ok(())
}
