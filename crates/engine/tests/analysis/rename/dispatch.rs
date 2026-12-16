use super::*;

#[tokio::test]
async fn typed_callbacks_and_bounded_overloads_keep_java8_dispatch_after_rename() -> Result<()> {
    let java = r#"public class Dispatch {
    interface Callback<T> { T run(); }
    static Callback<int[]> callback() { return () -> new int[]{1}; }
    static <T> T execute(Callback<T> callback) {return callback.run();}
    static <T> T first(T[] items) {return items[0];}
    static int pick(int[] n) {return 1;}
    static int pick(Integer n) {return 2;}
    static int pick(int[][] n) {return 4;}
    static <T extends Number> int choose(T n){return 8;}
    static int choose(Object o){return 16;}
    public static void main(String[] args){
        int value=pick(execute(callback()));
        value+=pick(execute((Callback<int[][]>) () -> new int[2][3]));
        value+=pick(first(new int[2][3]));
        value+=pick(Integer.valueOf(7));
        value+=choose("ok");
        value+=choose(new int[2]);
        value+=choose(Integer.valueOf(5));
        System.out.println(value);
    }
}"#;
    let (root, e) = sample(&[("Dispatch.java", java)])?;
    let run = || {
        e.call(
            "execute_run_configuration",
            json!({"filePath":"Dispatch.java","line":11}),
            Default::default(),
        )
    };
    let before = run().await?;
    assert_eq!(before["output"], "48\n", "{before}");
    for (symbol, next, context, count) in [
        ("pick", "list", "int pick(int[] n)", 2),
        ("pick", "matrix", "int pick(int[][] n)", 1),
        ("choose", "number", "int choose(T n)", 1),
    ] {
        let result=rename(&e,json!({"pathInProject":"Dispatch.java","symbolName":symbol,"newName":next,"contextSnippet":context})).await?;
        assert_eq!(result["applied"], true, "{result}");
        assert_eq!(result["affects"]["usages"], count, "{result}");
    }
    let edited = fs::read_to_string(root.path().join("Dispatch.java"))?;
    for needle in [
        "list(execute(callback()))",
        "matrix(execute((Callback<int[][]>)",
        "list(first(new int",
        "choose(\"ok\")",
        "choose(new int[2])",
        "number(Integer.valueOf(5))",
    ] {
        assert!(edited.contains(needle), "{needle}\n{edited}");
    }
    let after = run().await?;
    assert_eq!(after["exitCode"], 0, "{after}");
    assert_eq!(after["output"], before["output"], "{after}");
    Ok(())
}

#[tokio::test]
async fn intersections_require_every_bound_and_keep_method_variables_local() -> Result<()> {
    let java = r#"import java.lang.annotation.*;
@Target(ElementType.TYPE_USE) @interface Present {}
class Check<T> {
    interface Tag {}
    static class Base {}
    static class Yes extends Base implements Tag {}
    static class Sub extends Yes {}
    <T extends @Present Number & /* honor both */ Comparable<? super T>> int call(T value){return 1;}
    int call(Object value){return 2;}
    <U extends Base & Tag> int use(U value){return 3;}
    int use(Object value){return 4;}
    int run(Number n,Check<String> obj) {
        return obj.call(n)+obj.call("skip")+obj.call(7)+obj.call(Integer.valueOf(1))
                +use(new Base())+use(new Yes())+use(new Sub());
    }
}"#;
    let (root, e) = sample(&[("Check.java", java)])?;
    for (name, next, context) in [
        ("call", "ordered", "int call(T value)"),
        ("use", "tagged", "int use(U value)"),
    ] {
        let change = rename(&e,json!({"pathInProject":"Check.java","symbolName":name,"newName":next,"contextSnippet":context})).await?;
        assert_eq!(change["affects"]["usages"], 2, "{change}");
    }
    let after = fs::read_to_string(root.path().join("Check.java"))?;
    assert!(
        after.contains(
            r#"obj.call(n)+obj.call("skip")+obj.ordered(7)+obj.ordered(Integer.valueOf(1))"#
        ),
        "{after}"
    );
    assert!(
        after.contains("use(new Base())+tagged(new Yes())+tagged(new Sub())"),
        "{after}"
    );
    Ok(())
}

#[tokio::test]
async fn sdk_conversions_use_the_calling_module_and_refresh_without_source_edits() -> Result<()> {
    let old =
        r#"<module><component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_1_8"/></module>"#;
    let new = old.replace("JDK_1_8", "JDK_17");
    let (root, e) = sample(&[
        (
            ".idea/modules.xml",
            r#"<project><modules>
            <module filepath="$PROJECT_DIR$/legacy/old.iml"/>
            <module filepath="$PROJECT_DIR$/current/new.iml"/>
            </modules></project>"#,
        ),
        ("legacy/old.iml", old),
        ("current/new.iml", &new),
        (
            "legacy/Entry.java",
            "class Entry {static int compare(Comparable<?> o){return 1;} static int compare(Object o){return 2;}}",
        ),
        (
            "legacy/A.java",
            "class A {int a=Entry.compare(new StringBuilder()); int b=Entry.compare(\"x\");}",
        ),
        (
            "current/B.java",
            "class B {int c=Entry.compare(new StringBuilder()); int d=Entry.compare(new Object());}",
        ),
    ])?;
    let mut query = json!({"pathInProject":"legacy/Entry.java","symbolName":"compare","newName":"ordered","contextSnippet":"compare(Comparable<?> o)","preview":true});
    for (level, count) in [(&new[..], 2), (old, 1), (&new, 2)] {
        fs::write(root.path().join("current/new.iml"), level)?;
        let plan = rename(&e, query.clone()).await?;
        assert_eq!(plan["affects"]["usages"], count, "{plan}");
    }
    query["preview"] = json!(false);
    let result = rename(&e, query).await?;
    assert_eq!(result["applied"], true, "{result}");
    let a = fs::read_to_string(root.path().join("legacy/A.java"))?;
    let b = fs::read_to_string(root.path().join("current/B.java"))?;
    assert!(
        a.contains("Entry.compare(new StringBuilder()); int b=Entry.ordered(\"x\")"),
        "{a}"
    );
    assert!(
        b.contains("Entry.ordered(new StringBuilder()); int d=Entry.compare(new Object())"),
        "{b}"
    );
    Ok(())
}

#[tokio::test]
async fn package_qualified_calls_reach_the_right_tests_but_value_receivers_do_not() -> Result<()> {
    let (temp, e) = sample(&[
        (
            "Main.java",
            r#"package org.app;
public class Main {
    public static int pick(int x){return x;}
    public static int pick(String s){return 0;}
    public static class Inner {public static int id(){return 8;}}
}"#,
        ),
        (
            "Check.java",
            r#"package tests;
import org.junit.Test;
class Check {
    @Test public void selected(){org.app.Main.pick(7);}
    @Test public void string(){org.app.Main.pick("other");}
    @Test public void nested(){org.app.Main.Inner.id();}
    @Test public void shadowed(){Holder org=null;org.app.Main.pick(7);}
    @Test public void computed(){get().app.Main.pick(1);}
    @Test public void chained(){org.app.Main.pick(java.lang.Integer.parseInt("8"));}
    Holder get(){return null;}
}
class Holder { Missing app; }"#,
        ),
        (
            "More.kt",
            r#"package tests
import org.junit.Test
class More {
    @Test fun mixed() { org.app.Main.pick(2) }
}"#,
        ),
    ])?;
    let affected = e
        .call(
            "find_affected_tests",
            json!({"symbolFqn":"org.app.Main.pick(int)"}),
            Default::default(),
        )
        .await?;
    assert_eq!(affected["total"], 3, "{affected}");
    for method in ["selected", "chained", "mixed"] {
        assert!(affected["tests"].to_string().contains(method), "{affected}");
    }
    let nested = e
        .call(
            "find_affected_tests",
            json!({"symbolFqn":"org.app.Main.Inner.id()"}),
            Default::default(),
        )
        .await?;
    assert_eq!(nested["total"], 1, "{nested}");
    let result=rename(&e,json!({"pathInProject":"Main.java","symbolName":"pick","contextSnippet":"int pick(int x)","newName":"number"})).await?;
    assert_eq!(result["affects"]["usages"], 3, "{result}");
    let after = fs::read_to_string(temp.path().join("Check.java"))?;
    assert!(
        after.contains("selected(){org.app.Main.number(7);}"),
        "{after}"
    );
    assert!(
        after.contains("org.app.Main.number(java.lang.Integer.parseInt"),
        "{after}"
    );
    assert!(
        after.contains("Holder org=null;org.app.Main.pick(7)"),
        "{after}"
    );
    assert!(after.contains("get().app.Main.pick(1)"), "{after}");
    assert!(fs::read_to_string(temp.path().join("More.kt"))?.contains("Main.number(2)"));
    Ok(())
}
