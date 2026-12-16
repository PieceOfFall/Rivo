use super::*;

#[tokio::test]
async fn java8_null_comparisons_keep_profile_overrides_and_reachable_facts() -> Result<()> {
    for (body, expr, value) in [
        (
            "String s=\"hello\"; return s == null ? 0 : s.length();",
            "s == null",
            "false",
        ),
        (
            "Object o=new Object(); return o != null ? o.hashCode() : 0;",
            "o != null",
            "true",
        ),
        (
            "String s=null; if(s==null) return 0; return s.length();",
            "s==null",
            "true",
        ),
        (
            "String s=args[0]; int n=s.length(); return s == null?0:n;",
            "s == null",
            "false",
        ),
        (
            "String s=args[0]; assert s != null; return s == null?0:1;",
            "s == null",
            "false",
        ),
        (
            "String s=args[0]; java.util.Objects.requireNonNull(s); return s == null?0:1;",
            "s == null",
            "false",
        ),
    ] {
        expect(
            body,
            CONSTANT,
            expr,
            &format!("Condition '{expr}' is always '{value}'"),
        )
        .await?;
    }
    let code = source("String s=null;\nreturn s.length();");
    let (root, engine) = workspace(&[("Inspect.java", &code)])?;
    let dir = root.path().join(".idea/inspectionProfiles");
    fs::create_dir_all(&dir)?;
    let path = dir.join("Project_Default.xml");
    fs::write(
        &path,
        r#"<profile><inspection_tool class="DataFlowIssue" enabled="true" level="ERROR"/></profile>"#,
    )?;
    let promoted = findings(&engine, "Inspect", "error").await?;
    assert_eq!(promoted.len(), 1, "{promoted:?}");
    assert_eq!(promoted[0]["inspectionId"], DATA);
    fs::write(
        &path,
        r#"<profile><inspection_tool class="DataFlowIssue" enabled="false"/></profile>"#,
    )?;
    assert!(
        !findings(&engine, "Inspect", "warning")
            .await?
            .iter()
            .any(|p| p["inspectionId"] == DATA)
    );
    Ok(())
}

#[tokio::test]
async fn exceptional_evaluation_is_not_a_normal_constant_result() -> Result<()> {
    for body in [
        "String s=args[0]; return s==null && s.isEmpty() ? 1:0;",
        "String s=args[0]; return s!=null || s.isEmpty() ? 1:0;",
    ] {
        assert!(inspect(body, CONSTANT).await?.is_empty(), "{body}");
    }
    for (body, at, what) in [
        ("String s=null; String t=s; return t.length();", "s;", "s"),
        ("RuntimeException e=null; throw e;", "e;", "e"),
        (
            "String[] a=null; for(String s:a) return s.length(); return 0;",
            "a)",
            "a",
        ),
    ] {
        expect(
            body,
            CONSTANT,
            at,
            &format!("Value '{what}' is always 'null'"),
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn java8_unused_formals_are_local_to_their_method() -> Result<()> {
    expect(
        "String s=null; return s.length();",
        "unused",
        "args)",
        "Parameter 'args' is never used",
    )
    .await?;
    for body in [
        "return args.length;",
        "java.util.function.IntSupplier c=()->args.length;return c.getAsInt();",
    ] {
        assert!(inspect(body, "unused").await?.is_empty(), "{body}");
    }
    Ok(())
}

#[tokio::test]
async fn inspection_suppression_follows_java_declarations() -> Result<()> {
    for (target, attribute) in [
        (
            "static int run",
            r#"@SuppressWarnings("ConstantConditions")"#,
        ),
        (
            "public class Inspect",
            r#"@java.lang.SuppressWarnings({"unused", "DataFlowIssue"})"#,
        ),
        ("static int run", r#"@SuppressWarnings("all")"#),
    ] {
        let code = source("String s=null; return s.length();")
            .replace(target, &format!("{attribute} {target}"));
        let (_root, engine) = workspace(&[("Inspect.java", &code)])?;
        let problems = findings(&engine, "Inspect", "warning").await?;
        assert!(
            !problems.iter().any(|p| p["inspectionId"] == DATA),
            "{attribute}: {problems:?}"
        );
    }
    Ok(())
}
