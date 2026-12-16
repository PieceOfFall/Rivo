//! Java 8 library-aware inspections. Lookalikes need their own binding.
use super::{Result, Value, findings, workspace};

async fn inspect(code: &str) -> Result<Vec<Value>> {
    let source = format!("package tester;\npublic class TextOps {{\n    {code}\n}}");
    let (_root, engine) = workspace(&[("TextOps.java", &source)])?;
    findings(&engine, "TextOps", "warning").await
}

fn rule<'a>(rows: &'a [Value], id: &str) -> Vec<&'a Value> {
    rows.iter()
        .filter(|row| row["inspectionId"] == id)
        .collect()
}

#[tokio::test]
async fn zero_comparisons_resolve_methods_and_keep_the_original_expression() -> Result<()> {
    let rows = inspect(
        r#"boolean run(String s,String[] values,java.util.List<String> list,
        java.util.Map<String,String> map,CharSequence cs,StringBuilder builder) {
        final int n=0;
        return s.length() == n
            || ((s.length())) > (0)
            || 1 <= list.size()
            || map.size()!=0L
            || values[0].trim().length() < 1
            || java.util.Arrays.asList(values).size()==0
            || builder.length()==0
            || cs.length()==0
            || values.length==0;
    }"#,
    )
    .await?;
    let hints = rule(&rows, "SizeReplaceableByIsEmpty");
    assert_eq!(hints.len(), 6, "{rows:?}");
    for (row, (from, to)) in hints.iter().zip([
        ("s.length() == n", "s.isEmpty()"),
        ("((s.length())) > (0)", "!s.isEmpty()"),
        ("1 <= list.size()", "!list.isEmpty()"),
        ("map.size()!=0L", "!map.isEmpty()"),
        (
            "values[0].trim().length() < 1",
            "values[0].trim().isEmpty()",
        ),
        (
            "java.util.Arrays.asList(values).size()==0",
            "java.util.Arrays.asList(values).isEmpty()",
        ),
    ]) {
        assert_eq!(
            row["description"],
            format!("'{from}' can be replaced with '{to}'")
        );
    }
    Ok(())
}

#[tokio::test]
async fn size_hint_requires_an_applicable_no_argument_replacement() -> Result<()> {
    let rows = inspect(
        r#"static class A{ int size(){return 1;} }
    static class B extends A { boolean isEmpty(int n){return n==0;} }
    static class C extends A { boolean isEmpty(){return size()==0;} }
    boolean run(A a,B b,C c){
        return a.size()==0 || b.size()==0 || c.size()==0;
    }"#,
    )
    .await?;
    let hints = rule(&rows, "SizeReplaceableByIsEmpty");
    assert_eq!(hints.len(), 1, "{rows:?}");
    assert_eq!(
        hints[0]["description"],
        "'c.size()==0' can be replaced with 'c.isEmpty()'"
    );
    Ok(())
}

#[tokio::test]
async fn substring_uses_the_same_receiver_and_string_methods_use_the_bound_owner() -> Result<()> {
    let rows = inspect(
        r#"String run(String a,String b,Object value) {
        String first=a.toString();
        String second=value.toString();
        String third=a.substring(0);
        String fourth=a.substring(0,a.length());
        String fifth=a.substring(1,a.length());
        String sixth=a.substring(1,b.length());
        String next=new String(a);
        return first+second+third+fourth+fifth+sixth+next;
    }"#,
    )
    .await?;
    let hints = rule(&rows, "StringOperationCanBeSimplified");
    assert_eq!(hints.len(), 5, "{rows:?}");
    for (row, (line, description)) in hints.iter().zip([
        (4, "Call to 'toString()' is redundant"),
        (6, "Call to 'substring()' is redundant"),
        (7, "Call to 'substring()' is redundant"),
        (8, "Unnecessary string length argument"),
        (10, "'new String()' is redundant"),
    ]) {
        assert_eq!(row["line"], line);
        assert_eq!(row["description"], description);
    }
    Ok(())
}

#[tokio::test]
async fn replacement_hints_exclude_regexes_substitutions_unknown_values_and_unrelated_overloads()
-> Result<()> {
    let rows = inspect(
        r#"static class Text {String replaceAll(String p,String q){return p+q;}}
    String run(String s,String pattern,String replacement,Text t) {
        String x=s.replaceAll("abc","def");
        x=x.replaceAll("中文","文字");
        x=x.replaceAll(".","1");
        x=x.replaceAll("\\.","1");
        x=x.replaceAll("a+","b");
        x=x.replaceAll("a","$0");
        x=x.replaceAll(pattern,"b");
        x=x.replaceAll("a",replacement);
        x=t.replaceAll("a","b");
        //noinspection ReplaceAllNonRegex
        return x.replaceAll("a","b");
    }"#,
    )
    .await?;
    let literal = rule(&rows, "ReplaceAllNonRegex");
    assert_eq!(literal.len(), 2, "{rows:?}");
    assert_eq!(literal[0]["line"], 5);
    assert_eq!(literal[1]["line"], 6);
    let dot = rule(&rows, "ReplaceAllDot");
    assert_eq!(dot.len(), 1);
    assert_eq!(dot[0]["line"], 7);
    assert_eq!(
        dot[0]["description"],
        "Suspicious regex expression \".\" in call to 'replaceAll()'"
    );
    Ok(())
}

#[tokio::test]
async fn strict_mirrors_idea_suggestions_but_enhanced_requires_a_boolean_replacement() -> Result<()>
{
    let code = r#"package tester;
public class TextOps {
    static class IntEmpty {int size(){return 42;} int isEmpty(){return 0;}}
    static class BoolEmpty {int size(){return 42;} boolean isEmpty(){return false;}}
    boolean check(IntEmpty n, BoolEmpty b){
        return n.size()==0 || b.size()==0;
    }
}"#;
    let (root, strict) = workspace(&[("TextOps.java", code)])?;
    let enhanced = rivo_engine::Engine::new(
        &[root.path().into()],
        rivo_engine::Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    for (engine, expected) in [(&strict, 2), (&enhanced, 1)] {
        let rows = findings(engine, "TextOps", "warning").await?;
        let hints = rule(&rows, "SizeReplaceableByIsEmpty");
        assert_eq!(hints.len(), expected, "{rows:?}");
        assert_eq!(
            hints.last().unwrap()["description"],
            "'b.size()==0' can be replaced with 'b.isEmpty()'"
        );
    }
    Ok(())
}

#[tokio::test]
async fn array_elements_and_known_string_operations_retain_their_identity() -> Result<()> {
    let rows = inspect(
        r#"String pick(String[] args){return args[(int)(System.nanoTime()&1)];}
    String run(String[] args){
        final int ZERO=0;
        String a=args[0].substring(1,args[0].length());
        String b=args[0].substring(1,args[1].length());
        String c=pick(args).substring(1,pick(args).length());
        String d=args[0].trim().substring(2,args[0].trim().length());
        String e=args[0].substring(ZERO);
        String f=new String(args[0].toCharArray());
        return a+b+c+d+e+f;
    }"#,
    )
    .await?;
    let hints = rule(&rows, "StringOperationCanBeSimplified");
    assert_eq!(hints.len(), 3, "{rows:?}");
    for (row, line) in hints.iter().zip([6, 9, 10]) {
        assert_eq!(row["line"], line);
    }
    Ok(())
}

#[tokio::test]
async fn comparisons_and_identical_arguments_require_proven_string_values() -> Result<()> {
    let rows = inspect(
        r#"String run(String[] args, Object obj) {
        String a=args[0];
        if (a==null || a==obj) return a;
        if (a==args[1]) return a.replace("x","x");
        if (a!="word") return a.replace('x','x');
        if (a.equals("")) return a.replace(args[0],args[0]);
        if (a.equals(a)) return a.replace(args[0],args[1]);
        return a;
    }"#,
    )
    .await?;
    let equality = rule(&rows, "StringEquality");
    assert_eq!(equality.len(), 2, "{rows:?}");
    assert_eq!(equality[0]["column"], 14);
    assert_eq!(
        equality[1]["description"],
        "String values are compared using '!=', not 'equals()'"
    );
    let same = rule(&rows, "DataFlowIssue")
        .into_iter()
        .filter(|w| {
            w["description"]
                .as_str()
                .unwrap()
                .starts_with("Arguments of 'replace'")
        })
        .count();
    assert_eq!(same, 3);
    assert_eq!(rule(&rows, "StringEqualsEmptyString").len(), 1);
    assert_eq!(rule(&rows, "EqualsWithItself").len(), 1);
    Ok(())
}

#[tokio::test]
async fn literal_replacements_allow_final_constants_but_keep_group_references_and_backslashes()
-> Result<()> {
    let rows = inspect(
        r#"int run(String s,String regex) {
        final String old="abc", next="hello";
        s=s.replaceAll(old,next);
        s=s.replaceAll("\n"," ");
        s=s.replaceAll("x","\\$");
        s=s.replaceAll("x","\\\\");
        s=s.replaceAll("a|b","z");
        s=s.replaceAll("a","$1");
        s=s.replaceAll(regex,".");
        return s.split(".").length;
    }"#,
    )
    .await?;
    let hints = rule(&rows, "ReplaceAllNonRegex");
    assert_eq!(hints.len(), 2, "{rows:?}");
    let split = rule(&rows, "ReplaceAllDot");
    assert_eq!(split.len(), 1);
    assert_eq!(
        split[0]["description"],
        "Suspicious regex expression \".\" in call to 'split()'"
    );
    Ok(())
}
