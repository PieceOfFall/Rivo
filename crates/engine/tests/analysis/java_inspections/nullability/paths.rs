use super::*;

#[tokio::test]
async fn java8_flow_distinguishes_nullable_paths_from_certain_failure() -> Result<()> {
    for (body, at, method, certainty) in [
        (
            "String s = null;\nreturn s.length();",
            "length",
            "length",
            "will",
        ),
        (
            "String s = null;\nreturn (s).length();",
            "length",
            "length",
            "will",
        ),
        (
            "String s = null;\nreturn \"😀\".hashCode() + s.length();",
            "length",
            "length",
            "will",
        ),
        (
            "String s;\ns = null;\nreturn s.trim().length();",
            "trim",
            "trim",
            "will",
        ),
        (
            "String s = null;\nString t=s;\nreturn t.length();",
            "length",
            "length",
            "will",
        ),
        (
            "String s = args[0];\nif (null != s) return 1;\nreturn s.length();",
            "length",
            "length",
            "will",
        ),
        (
            "String s=args[0];\nreturn s==null && s.isEmpty() ? 1 : 0;",
            "isEmpty",
            "isEmpty",
            "will",
        ),
        (
            "String s=args[0];\nreturn s!=null || s.isEmpty() ? 1 : 0;",
            "isEmpty",
            "isEmpty",
            "will",
        ),
        (
            "String s=args[0];\nreturn s!=null ? 0 : s.length();",
            "length",
            "length",
            "will",
        ),
        (
            "String s=args[0];\nif(java.util.Objects.isNull(s)) return s.length();\nreturn 1;",
            "length",
            "length",
            "will",
        ),
        (
            "String s=args[0];\nwhile(s!=null) s=System.getenv(s);\nreturn s.length();",
            "length",
            "length",
            "will",
        ),
        (
            "String s=null;\nif(args.length>1) s=args[0];\nreturn s.length();",
            "length",
            "length",
            "may",
        ),
        (
            "String s=args.length>1 ? args[0] : null;\nreturn s.length();",
            "length",
            "length",
            "may",
        ),
        (
            "return (args.length>1 ? args[0] : null).length();",
            "length",
            "length",
            "may",
        ),
        (
            "String s=null;\nfor(String t:args) s=t;\nreturn s.length();",
            "length",
            "length",
            "may",
        ),
        (
            "String s=null;\njava.util.function.IntSupplier c=()->s.length();\nreturn c.getAsInt();",
            "length",
            "length",
            "will",
        ),
    ] {
        expect(
            body,
            DATA,
            at,
            &format!("Method invocation '{method}' {certainty} produce 'NullPointerException'"),
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn java8_flow_respects_guards_assignments_and_suppression() -> Result<()> {
    for body in [
        "String s=args[0]; return s.length();",
        "String s=args[0]; if(s==null) return 0; return s.length();",
        "String s=args[0]; if(s==null) s=\"ok\"; return s.length();",
        "String s=null; s=args[0]; return s.length();",
        "String s=args[0]; return s==null || s.isEmpty()?1:0;",
        "String s=args[0]; return s!=null && s.isEmpty()?1:0;",
        "String s=args[0]; return s!=null ? s.length() : 0;",
        "String s=null; if(s==null) return 0; return s.length();",
        "String s=args[0]; if(s==null) throw new IllegalArgumentException(); return s.length();",
        "String s=null;\n//noinspection DataFlowIssue\nreturn s.length();",
        "String s=null;\n//noinspection ConstantConditions\nreturn s.length();",
        "String s = \"null\"; return s.length();",
        "String s = null; return String.valueOf(s).length();",
        "String s = null; return (\"text\"+s).length();",
        "Inspect obj=null; return obj.run(args);",
    ] {
        assert!(inspect(body, DATA).await?.is_empty(), "{body}");
    }
    Ok(())
}

#[tokio::test]
async fn java8_alias_guards_expire_after_writes_and_control_flow_joins() -> Result<()> {
    for body in [
        "String s=args[0]; String t=s; if(s!=null) return 0; return t.length();",
        "String s=args[0]; String t=s; if(t!=null) return 0; return s.length();",
        "String s=args[0]; String t=s; String u=t; s=args[1]; if(t!=null) return 0; return u.length();",
        "String s=args[0]; String t; if(args.length>1)t=s; else t=s; if(t!=null)return 0; return s.length();",
    ] {
        expect(
            body,
            DATA,
            "length()",
            "Method invocation 'length' will produce 'NullPointerException'",
        )
        .await?;
    }
    for body in [
        "String s=args.length>1 ? null : args[0]; String t=s; if(t==null) return 0; return s.length();",
        "String s=args.length>1 ? null : args[0]; String t=s; if(s==null) return 0; return t.length();",
        "String s=args[0]; String t=s; s=null; return t.length();",
        "String s=args[0]; String t=s; if(args.length>1) t=args[1]; if(t!=null)return 0; return s.length();",
        "String s=args[0]; {String t=s;} String t=null; if(t!=null)return 0; return s.length();",
    ] {
        assert!(inspect(body, DATA).await?.is_empty(), "{body}");
    }
    Ok(())
}

#[tokio::test]
async fn loop_condition_is_checked_beyond_the_first_iteration() -> Result<()> {
    for body in [
        "String s=null; while(s==null)s=System.getenv(\"HOME\"); return s.length();",
        "String s=null; while(s==null){ if(args.length<1)break; s=args[0]; } return s.length();",
    ] {
        assert!(inspect(body, CONSTANT).await?.is_empty(), "{body}");
    }
    Ok(())
}

#[tokio::test]
async fn empty_iteration_path_and_loop_body_can_both_establish_null() -> Result<()> {
    let body = "String s=null; for(String t:args) { s=t; if(s!=null) return s.length(); } return s.length();";
    expect(
        body,
        DATA,
        "length()",
        "Method invocation 'length' will produce 'NullPointerException'",
    )
    .await?;
    let body = "String s=null; while(args.length>1) { s=args[0]; if(s!=null) return s.length(); } return s.length();";
    expect(
        body,
        DATA,
        "length()",
        "Method invocation 'length' will produce 'NullPointerException'",
    )
    .await?;
    Ok(())
}
