use super::*;

#[tokio::test]
async fn java8_dereference_context_and_unboxing_use_their_own_source_positions() -> Result<()> {
    for (body, at, what) in [
        (
            "int[] a=null; return a.length;",
            "a.length",
            "Dereference of 'a' will",
        ),
        (
            "String[] a=null; return a[0].length();",
            "a[0]",
            "Array access 'a[0]' will",
        ),
        (
            "int[] a=args.length==1?null:new int[3]; return a[0];",
            "a[0]",
            "Array access 'a[0]' may",
        ),
        (
            "int[] a=null; a[0]=1; return 0;",
            "a[0]",
            "Array access 'a[0]' will",
        ),
        (
            "String[] a=null; for(String s:a) return s.length(); return 0;",
            "a)",
            "Dereference of 'a' will",
        ),
        (
            "String s=null; java.util.function.IntSupplier f=s::length; return f.getAsInt();",
            "s::",
            "Dereference of 's' will",
        ),
        (
            "String s=null; switch(s){case \"ok\":return 1;default:return 0;}",
            "s)",
            "Dereference of 's' will",
        ),
        (
            "RuntimeException e=null; throw e;",
            "e;",
            "Dereference of 'e' will",
        ),
        (
            "Object x=null; synchronized(x){return 1;}",
            "x)",
            "Dereference of 'x' will",
        ),
        ("Integer n=null; return n;", "n;", "Unboxing of 'n' may"),
        ("Boolean b=null; return b?1:2;", "b?", "Unboxing of 'b' may"),
        (
            "Integer n=null; int v=n; return v;",
            "n;",
            "Unboxing of 'n' may",
        ),
        (
            "Integer n=args.length>1 ? 1 : null; return n+1;",
            "n+",
            "Unboxing of 'n' may",
        ),
    ] {
        expect(
            body,
            DATA,
            at,
            &format!("{what} produce 'NullPointerException'"),
        )
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn java8_sdk_static_members_do_not_dereference_null_qualifiers() -> Result<()> {
    for body in [
        "String s=null; return s.valueOf(args[0]).length();",
        "Integer n=null; return n.MAX_VALUE;",
        "Integer n=null; return n.intValue()+n.MAX_VALUE;",
        "String s=null; return ((String)s).valueOf(1).length();",
    ] {
        let findings = inspect(body, DATA).await?;
        if body.contains("intValue") {
            assert_eq!(findings.len(), 1, "{body}: {findings:?}");
            assert!(
                findings[0]["description"]
                    .as_str()
                    .unwrap()
                    .contains("intValue")
            );
        } else {
            assert!(findings.is_empty(), "{body}: {findings:?}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn narrowing_requires_proven_input_type_and_an_unchanged_binding() -> Result<()> {
    expect(
        "Object s=args[0]; if (s instanceof String) return 0; return 1;",
        DATA,
        "s instanceof",
        "Condition 's instanceof String' is redundant and can be replaced with a null check",
    )
    .await?;
    for body in [
        "Object o=args[0]; o=System.getProperties().get(\"key\"); return o instanceof String?0:1;",
        "Object o=System.getProperties().get(\"key\"); return o instanceof String?0:1;",
    ] {
        assert!(inspect(body, DATA).await?.is_empty(), "{body}");
    }
    Ok(())
}

#[tokio::test]
async fn boxed_updates_reference_comparison_and_boolean_tests_are_distinct() -> Result<()> {
    expect(
        "Integer n=null; n++; return 0;",
        DATA,
        "n++",
        "Unboxing of 'n' may produce 'NullPointerException'",
    )
    .await?;
    expect(
        "Integer n=null; return (\"abc\"+n).length();",
        CONSTANT,
        "n)",
        "Value 'n' is always 'null'",
    )
    .await?;
    let body = "Integer n=null; Integer m=args.length; return m==n?1:0;";
    assert!(inspect(body, DATA).await?.is_empty());
    let issues = inspect(body, CONSTANT).await?;
    assert_eq!(issues.len(), 2, "{issues:?}");
    assert!(
        issues
            .iter()
            .any(|p| p["description"] == "Condition 'm==n' is always 'false'")
    );
    assert!(
        inspect("Boolean b=null; if(b)return 1;return 0;", CONSTANT)
            .await?
            .is_empty()
    );
    Ok(())
}

#[tokio::test]
async fn static_qualifiers_and_null_arguments_use_different_highlights() -> Result<()> {
    let body = "String s=null; return ((String)s).valueOf(1).length();";
    expect(
        body,
        "AccessStaticViaInstance",
        "((String)",
        "Static member 'java.lang.String.valueOf(int)' accessed via instance reference",
    )
    .await?;
    expect(body, CONSTANT, "s).value", "Value 's' is always 'null'").await?;
    expect(
        "String s=null; java.util.Objects.requireNonNull(s); return s.length();",
        DATA,
        "requireNonNull",
        "The call to 'requireNonNull' always fails, according to its method contracts",
    )
    .await?;
    Ok(())
}
