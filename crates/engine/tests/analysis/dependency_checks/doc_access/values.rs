//! Initializer expressions shared by JavadocReference and quick documentation.
use super::{Result, errors, fs, missing, module, open};

#[tokio::test]
async fn value_requires_a_unique_static_field_with_a_constant_initializer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Client.java"),
        r#"package demo;
/** {@value #OK} {@value #NEXT} {@value #writable} {@value writable}
 * {@value #unknown}
 * {@value Client#read()}
 * {@value #instance}
 * {@value #dynamic}
 * {@value #unset}
 * {@value #mix}
 * {@value #STATIC}
 */
class Client {
    static final int OK = 4, NEXT = OK + 1;
    static int writable = 3;
    static final String STATIC = "hello";
    int instance = 1;
    static int dynamic = read();
    static int unset;
    static int read() { return 2; }
    void mix(String s) {}
    void mix(int i) {}
}"#,
    )?;
    let engine = open(root)?;
    let expected = |line, what: &str| (line, format!("@value tag must reference a {what}"));
    assert_eq!(
        errors(&engine, "src/demo/Client.java").await?,
        [
            missing(3, "unknown"),
            expected(4, "field"),
            expected(5, "static field"),
            expected(6, "field with a constant initializer"),
            expected(7, "field with a constant initializer"),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn value_expressions_keep_binary_constants_and_require_both_conditional_operands()
-> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Values.java"),
        r#"package demo;
/** {@value #LIMIT} {@value #FLOAT} {@value #OFF} {@value #CHOOSE}
 * {@value #MAYBE} {@value #OTHER} {@value #DYNAMIC}
 * {@value Integer#MAX_VALUE} {@value System#out}
 */
public class Values {
    static int LIMIT = Integer.MAX_VALUE;
    static double FLOAT = -1.25;
    static boolean OFF = !true;
    static int CHOOSE = true ? 1 : 2;
    static int MAYBE = true ? 1 : get();
    static int OTHER = false ? get() : 2;
    static int DYNAMIC = get();
    static int get() { return 2; }
}"#,
    )?;
    let engine = open(root)?;
    let invalid = |line| {
        (
            line,
            "@value tag must reference a field with a constant initializer".to_owned(),
        )
    };
    assert_eq!(
        errors(&engine, "src/demo/Values.java").await?,
        [invalid(3), invalid(3), invalid(3), invalid(4)]
    );
    Ok(())
}

#[tokio::test]
async fn format_string_is_separate_from_the_value_reference() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    let path = root.join("app.iml");
    fs::write(
        &path,
        fs::read_to_string(&path)?.replace("JDK_1_8", "JDK_21"),
    )?;
    fs::write(
        root.join("src/demo/Format.java"),
        r#"package demo;
/** {@value %04d #n} {@value %x Format#n}
 * {@value %s #missing} {@value %d Format#absent}
 * {@value %s #item}
 * {@value %x} {@value "%.1f" #missing}
 */
class Format { static int n=3; int item; }"#,
    )?;
    let engine = open(root)?;
    assert_eq!(
        errors(&engine, "src/demo/Format.java").await?,
        [
            missing(3, "missing"),
            missing(3, "absent"),
            (4, "@value tag must reference a static field".to_string())
        ]
    );
    Ok(())
}

#[tokio::test]
async fn compiled_initializer_evaluation_is_distinct_from_reading_a_constant_variable() -> Result<()>
{
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    fs::write(
        root.join("src/demo/Fields.java"),
        r#"package demo;
/** {@value Double#NaN} {@value Float#NEGATIVE_INFINITY}
 * {@value Double#MIN_VALUE} {@value #NAN} {@value #INF} {@value #EXPR}
 * {@value #BOXED} {@value #AFTER}
 */
class Fields {
    static double NAN=Double.NaN;
    static double INF=Double.POSITIVE_INFINITY;
    static double EXPR=0.0/0.0;
    static final Integer BOXED=1;
    static int AFTER=BOXED;
}"#,
    )?;
    let engine = open(root)?;
    let invalid = |line| {
        (
            line,
            "@value tag must reference a field with a constant initializer".to_owned(),
        )
    };
    assert_eq!(
        errors(&engine, "src/demo/Fields.java").await?,
        [invalid(2), invalid(2), invalid(4)]
    );
    Ok(())
}

#[tokio::test]
async fn class_literal_initializers_have_psi_types_in_value_tags() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    module(root, "")?;
    let path = "src/demo/Example.java";
    fs::write(
        root.join(path),
        r#"package demo;
class Example {
    static final Class<?> CLS=String.class, INT=int.class, ARR=String[][].class, NEST=java.util.Map.Entry.class;
    /** {@value #CLS} {@value #INT} {@value #ARR} {@value #NEST} */
    public void showValues(){}
}"#,
    )?;
    let engine = open(root)?;
    assert_eq!(errors(&engine, path).await?, []);
    let result = engine
        .call(
            "get_symbol_info",
            serde_json::json!({"filePath": path,"line":5,"column":17}),
            Default::default(),
        )
        .await?;
    let doc = result["documentation"].as_str().unwrap();
    assert!(doc.contains("[PsiType:String](psi_element://demo.Example#CLS) [PsiType:int](psi_element://demo.Example#INT)"), "{doc}");
    assert!(doc.contains("[PsiType:String[][]](psi_element://demo.Example#ARR) [PsiType:Entry](psi_element://demo.Example#NEST)"), "{doc}");
    Ok(())
}
