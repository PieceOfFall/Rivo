//! Casting diagnostics use the resolved operand and the surrounding Java conversion.
use super::{Result, findings, workspace};

#[tokio::test]
async fn redundant_casts_report_the_type_and_keep_the_original_operand_text() -> Result<()> {
    let (_root, engine) = workspace(&[(
        "Cast.java",
        r#"package tester;
public class Cast {
    public static int inspect(String[] args) {
        synchronized ((Object)args) {
            if (((String)null) == null) {
                if (((String)args[0]).length() == (int)0) return 3;
            }
        }
        return ((Object)args[0]).hashCode();
    }
}
"#,
    )])?;
    for level in ["warning", "strong_warning"] {
        let rows = findings(&engine, "Cast", level).await?;
        let mut casts = rows
            .iter()
            .filter(|row| row["inspectionId"] == "RedundantCast")
            .map(|row| {
                (
                    row["line"].as_u64().unwrap(),
                    row["column"].as_u64().unwrap(),
                    row["description"].as_str().unwrap(),
                )
            })
            .collect::<Vec<_>>();
        casts.sort_unstable();
        assert_eq!(
            casts,
            [
                (4, 24, "Casting 'args' to 'Object' is redundant"),
                (5, 19, "Casting 'null' to 'String' is redundant"),
                (6, 23, "Casting 'args[0]' to 'String' is redundant"),
                (6, 52, "Casting '0' to 'int' is redundant"),
                (9, 18, "Casting 'args[0]' to 'Object' is redundant"),
            ],
            "{rows:?}"
        );
    }
    assert!(findings(&engine, "Cast", "error").await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn keep_downcasts_overload_selection_and_numeric_conversions() -> Result<()> {
    let (_root, engine) = workspace(&[(
        "Select.java",
        r#"package tester;
public class Select {
    static int pick(Object value) { return 1; }
    static int pick(String value) { return 2; }
    static int pick(long value) { return 3; }
    static int pick(int value) { return 4; }
    public static int run(String[] args, Object key) {
        long shifted = ((long)args.length) << 35;
        //noinspection RedundantCast
        int n = (int)args.length;
        return pick((Object)args[0]) + pick((Object)null)
             + pick((long)n) + pick((String)key) + (byte)n + (int)shifted;
    }
}
"#,
    )])?;
    let rows = findings(&engine, "Select", "warning").await?;
    assert!(
        !rows
            .iter()
            .any(|row| row["inspectionId"] == "RedundantCast"),
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn context_handles_boxing_array_widening_lambda_and_identical_overloads() -> Result<()> {
    let (_root, engine) = workspace(&[(
        "Context.java",
        r#"package tester;
public class Context {
    static int pick(Object value) { return 1; }
    static int pick(String value) { return 2; }
    static int one(Object value) { return 3; }
    public static int run(String[] args) {
        Object[] objects=(Object[])args;
        Integer size=(Integer)args.length;
        Number n=(Integer)args.length;
        CharSequence text=(CharSequence)args[0];
        long length=(long)12;
        java.util.function.Supplier<String> s=(java.util.function.Supplier<String>) () -> args[0];
        if (((CharSequence)args[0]).length()==0) return (int)size;
        return pick((String)null)+one((Object)args[0])+objects.length+n.intValue()
            +text.length()+(int)length+((java.lang.String)(s.get())).length();
    }
}
"#,
    )])?;
    let rows = findings(&engine, "Context", "warning").await?;
    let mut lines = rows
        .iter()
        .filter(|row| row["inspectionId"] == "RedundantCast")
        .map(|row| row["line"].as_u64().unwrap())
        .collect::<Vec<_>>();
    lines.sort_unstable();
    assert_eq!(lines, [7, 8, 9, 10, 11, 12, 13, 13, 14, 14, 15], "{rows:?}");
    assert!(rows.iter().any(|r| r["description"]
        == "Casting '() -> {...}' to 'java.util.function.Supplier<String>' is redundant"));
    Ok(())
}

#[tokio::test]
async fn keep_vararg_packing_annotated_types_and_observable_unboxing() -> Result<()> {
    let (_root, engine) = workspace(&[(
        "Required.java",
        r#"package tester;
@java.lang.annotation.Target(java.lang.annotation.ElementType.TYPE_USE)
@interface Important {}
public class Required {
    static int count(Object... values) { return values.length; }
    public static int run(String[] args, Integer n, Object obj, char c) {
        byte b=(byte)3;
        Object boxed=(int)n;
        Object wide=(long)args.length;
        String required=(@Important String)args[0];
        return count((Object)args)+((String)obj).length()+((Object)args[0]).toString().length()
            +((Object)args[0]).getClass().hashCode()+((String)null).length()+b
            +((double)n/3==1 ? 0 : 1)+(int)c+boxed.hashCode()+wide.hashCode()+required.length();
    }
    @SuppressWarnings("RedundantCast")
    public static int suppress(int n) { return (int)n; }
}
"#,
    )])?;
    let rows = findings(&engine, "Required", "warning").await?;
    assert!(
        !rows.iter().any(|r| r["inspectionId"] == "RedundantCast"),
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn static_method_receiver_gets_only_the_static_access_warning() -> Result<()> {
    let (_root, engine) = workspace(&[(
        "Access.java",
        r#"package tester;
public class Access {
    static int value;
    static int status() { return value; }
    int get() { return value; }
    public static int use(Access a, String s) {
        return ((Access)a).status()+((String)s).valueOf(1).length()
             + ((Access)a).value + ((Access)a).get()
             + ((Integer)Integer.valueOf(1)).MAX_VALUE;
    }
}
"#,
    )])?;
    let rows = findings(&engine, "Access", "warning").await?;
    let labels = |id| {
        rows.iter()
            .filter(|r| r["inspectionId"] == id)
            .map(|r| r["description"].as_str().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels("RedundantCast"),
        [
            "Casting 'a' to 'Access' is redundant",
            "Casting 'a' to 'Access' is redundant",
            "Casting 'Integer.valueOf(...)' to 'Integer' is redundant",
        ],
        "{rows:?}"
    );
    assert_eq!(
        labels("AccessStaticViaInstance"),
        [
            "Static member 'tester.Access.status()' accessed via instance reference",
            "Static member 'java.lang.String.valueOf(int)' accessed via instance reference",
            "Static member 'tester.Access.value' accessed via instance reference",
            "Static member 'java.lang.Integer.MAX_VALUE' accessed via instance reference",
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn cast_preview_and_receiver_keep_the_selected_signature() -> Result<()> {
    let (_root, engine) = workspace(&[(
        "Preview.java",
        r#"package tester;
public class Preview {
    public static int use(String[] args) {
        ((Object)args[0]).notifyAll();
        String text=((CharSequence)args[0]).toString();
        int n=((CharSequence)args[0]).subSequence(0,1).length();
        return ((String)String.valueOf(42)).length()+(int)(args.length==1 ? 42 : 3)
               + (int)(args.length==1 ? 42L : 3)+n+text.length();
    }
}
"#,
    )])?;
    let rows = findings(&engine, "Preview", "warning").await?;
    let labels = rows
        .iter()
        .filter(|r| r["inspectionId"] == "RedundantCast")
        .map(|r| r["description"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        labels,
        [
            "Casting 'args[0]' to 'Object' is redundant",
            "Casting 'args[0]' to 'CharSequence' is redundant",
            "Casting 'args[0]' to 'CharSequence' is redundant",
            "Casting 'String.valueOf(...)' to 'String' is redundant",
            "Casting '(args.length == 1 ? 42 : 3)' to 'int' is redundant",
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn raw_sdk_views_and_source_type_variables_retain_required_checks() -> Result<()> {
    let (_root, engine) = workspace(&[(
        "Adapt.java",
        r#"package tester;
import java.lang.reflect.Constructor;
import java.util.Collection;
import java.util.Map;
public class Adapt<T extends Collection> {
    static <T> Constructor<T> ctor(Class<T> c, Class<?>... args) throws Exception {
        return c.getConstructor(args);
    }
    public Map<String, Object> env() { return (Map) System.getenv(); }
    public T make(Class<?> type) throws Exception { return (T)ctor(type).newInstance(); }
    public T[] adapt(Object[] items) { return (T[])items; }
    public Object[] copy(String[] items) { return (Object[])items; }
}
"#,
    )])?;
    let rows = findings(&engine, "Adapt", "warning").await?;
    let lines: Vec<_> = rows
        .iter()
        .filter(|p| p["inspectionId"] == "RedundantCast")
        .map(|p| p["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [12], "{rows:?}");
    Ok(())
}
