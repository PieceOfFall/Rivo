//! Java 8 syntax, receiver binding and suppression through the public engine.
use super::{Result, Value, findings, workspace};

async fn inspect(text: &str, rule: &str) -> Result<Vec<Value>> {
    let (_root, engine) = workspace(&[("Style.java", text)])?;
    let diagnostics = findings(&engine, "Style", "warning").await?;
    Ok(diagnostics
        .into_iter()
        .filter(|d| d["inspectionId"] == rule)
        .collect())
}

#[tokio::test]
async fn synchronization_reports_local_bindings_but_not_fields_or_suppressed_locks() -> Result<()> {
    let source = r#"package tester;
public class Style {
    static final Object MUTEX = new Object();
    Object a;
    void lock(Object a){
        synchronized (a) { }
        synchronized ((a)) { }
        Object b = new Object();
        synchronized (b) { }
        synchronized (this.a) { }
        synchronized (MUTEX) { }
        final Object shared = MUTEX;
        synchronized(shared) { }
        //noinspection SynchronizationOnLocalVariableOrMethodParameter
        synchronized (b) { }
    }
    @SuppressWarnings("SynchronizationOnLocalVariableOrMethodParameter")
    void skip(Object a) { synchronized(a) {} }
}"#;
    let rows = inspect(source, "SynchronizationOnLocalVariableOrMethodParameter").await?;
    assert_eq!(rows.len(), 3, "{rows:?}");
    for (item, (line, column, message)) in rows.iter().zip([
        (6, 23, "Synchronization on method parameter 'a'"),
        (7, 24, "Synchronization on method parameter 'a'"),
        (9, 23, "Synchronization on local variable 'b'"),
    ]) {
        assert_eq!(item["line"], line);
        assert_eq!(item["column"], column);
        assert_eq!(item["severity"], "WARNING");
        assert_eq!(item["description"], message);
    }
    Ok(())
}

#[tokio::test]
async fn trailing_brackets_are_distinguished_from_standard_array_types_and_element_access()
-> Result<()> {
    let text = r#"package tester;
public class Style {
    int items[];
    int read()[] {return items;}
    int run(String args[], int[] prefix) {
        int first[] = {1}, second[] = {2};
        for (String row[] : new String[][]{args}) return row.length;
        //noinspection CStyleArrayDeclaration
        int hidden[] = {1};
        return prefix.length + first[0] + second[0] + hidden[0];
    }
}"#;
    let rows = inspect(text, "CStyleArrayDeclaration").await?;
    let expected = [
        "Field 'items' has C-style array type declaration",
        "Method 'read()' has C-style array return type declaration",
        "Parameter 'args' has C-style array type declaration",
        "Local variable 'first' has C-style array type declaration",
        "Local variable 'second' has C-style array type declaration",
        "Parameter 'row' has C-style array type declaration",
    ];
    assert_eq!(rows.len(), expected.len(), "{rows:?}");
    for (item, message) in rows.iter().zip(expected) {
        assert_eq!(item["description"], message);
        assert_eq!(item["severity"], "WARNING");
    }
    Ok(())
}

#[tokio::test]
async fn non_ascii_identifiers_report_the_first_non_ascii_character_not_literals_or_comments()
-> Result<()> {
    let source = r#"package tester;
public class Style {
    int total额;
    int run(int 数量) {
        // 中文 comments must remain valid
        String message = "中文";
        return 数量 + total额 + message.length();
    }
}"#;
    let rows = inspect(source, "NonAsciiCharacters").await?;
    assert_eq!(rows.len(), 6, "{rows:?}");
    let at = rows
        .iter()
        .map(|v| (v["line"].as_u64().unwrap(), v["column"].as_u64().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(at, [(3, 14), (3, 14), (4, 17), (7, 16), (7, 26), (7, 26)]);
    assert_eq!(rows[0]["description"], "Non-ASCII characters");
    assert_eq!(rows[1]["description"], "Non-ASCII symbols in ASCII word");
    Ok(())
}

#[tokio::test]
async fn suppression_comments_follow_one_statement_even_when_lines_are_shared_or_wrapped()
-> Result<()> {
    let source = r#"package tester;
public class Style {
    int count(int 参数){
        //noinspection NonAsciiCharacters
        int 值=参数; return 值;
    }
    int next(String[] args) {
        //noinspection NonAsciiCharacters
        int
           计数 = args.length;
        return 计数;
    }
    int same(String[] args){
        //noinspection NonAsciiCharacters
        int a宽b高 = args.length; return a宽b高;
    }
}"#;
    let rows = inspect(source, "NonAsciiCharacters").await?;
    assert_eq!(rows.len(), 7, "{rows:?}");
    let lines: Vec<_> = rows.iter().map(|r| r["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, [3, 5, 11, 15, 15, 15, 15]);
    assert!(rows[3]["column"].as_u64() < rows[5]["column"].as_u64());
    Ok(())
}

#[tokio::test]
async fn lock_scope_and_reassignment_change_the_sharing_decision() -> Result<()> {
    let source = r#"package tester;
public class Style {
    private static final Object MUTEX = new Object();
    Object get() {return MUTEX;}
    void lock(Object key) {
        Object a = MUTEX;
        synchronized (a) { }
        Object b = get();
        synchronized (b) { }
        Object c = MUTEX;
        c = key;
        synchronized (c) { }
        Runnable capture = () -> {synchronized(key){}};
        class Child { void use(){synchronized(key){}} }
        Runnable local = () -> { Object d=new Object();synchronized(d){} };
    }
}"#;
    let rows = inspect(source, "SynchronizationOnLocalVariableOrMethodParameter").await?;
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0]["line"], 12);
    assert_eq!(rows[1]["line"], 15);
    Ok(())
}

#[tokio::test]
async fn unicode_identifier_escapes_do_not_create_a_syntax_error_or_an_unused_alias() -> Result<()>
{
    let code = r#"package tester;
public class Style {
    public int run(int \u6570){
        int \u03c0=数;
        return π + \u03c0;
    }
    public static void main(String[] args){System.exit(new Style().run(args.length));}
}"#;
    let (_root, engine) = workspace(&[("Style.java", code)])?;
    let rows = findings(&engine, "Style", "warning").await?;
    assert!(
        !rows
            .iter()
            .any(|d| d["severity"] == "ERROR" || d["inspectionId"] == "unused"),
        "{rows:?}"
    );
    let escapes = rows
        .iter()
        .filter(|d| d["inspectionId"] == "UnnecessaryUnicodeEscape")
        .collect::<Vec<_>>();
    assert_eq!(escapes.len(), 3, "{rows:?}");
    assert_eq!(
        escapes[2]["description"],
        r"Unicode escape sequence '\u03c0' can be replaced with 'π'"
    );
    assert_eq!(escapes[2]["column"], 20);
    Ok(())
}

#[tokio::test]
async fn changing_the_project_profile_enables_promoted_checks_in_errors_only_queries() -> Result<()>
{
    let source = r#"package tester;
public class Style {
    public static void main(String[] args){
        if(args[0].length()==0)return;
        //noinspection SizeReplaceableByIsEmpty
        if(args[1].length()==0)return;
        int values[]={args.length};
        System.err.print(values[0]);
    }
}"#;
    let (root, engine) = workspace(&[("Style.java", source)])?;
    assert!(findings(&engine, "Style", "error").await?.is_empty());
    let dir = root.path().join(".idea/inspectionProfiles");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("Project_Default.xml"),
        r#"<profile>
        <inspection_tool class="SizeReplaceableByIsEmpty" level="ERROR" enabled="true"/>
        <inspection_tool class="CStyleArrayDeclaration" level="ERROR" enabled="false"/>
    </profile>"#,
    )?;
    let promoted = findings(&engine, "Style", "error").await?;
    assert_eq!(promoted.len(), 1, "{promoted:?}");
    assert_eq!(promoted[0]["inspectionId"], "SizeReplaceableByIsEmpty");
    assert_eq!(promoted[0]["severity"], "ERROR");
    assert_eq!(promoted[0]["line"], 4);
    std::fs::write(dir.join("Project_Default.xml"), "<profile/>")?;
    assert!(findings(&engine, "Style", "error").await?.is_empty());
    Ok(())
}
