//! CallHierarchyAnalyzer compares a signature and a Java provider key.
//! Their type names, separators, and handling of qualifiers differ.
use super::{Config, Engine, OUT, Result, alternatives, calls, fs, json};

const TYPES: &str = r#"package pads;
import java.util.*;
import java.lang.annotation.*;
@Target(ElementType.TYPE_USE)
@interface Qual {String value() default "";}
class Shape<T> {
    String [] [ ] span( String [] a [ ]) [ ] {return null;}
    Map <String,List < Integer >> span( int []... idx ) {return null;}
    Map <String,List < Integer >> span( int [] idx, int choices[][] ) {return null;}
    public List <? extends T []> select(Map<? super String, ? extends Number > m) {return null;}
    public List<? super String> select(java.util . List < ? extends  String[] > x) {return null;}
    public void select(Iterator <? > it) {}
    public <K> void select(java.util.Map.Entry<K, ? super T> p) {}
    public void select(Shape<List<String>>.Cell<Byte> item) {}
    public void raw( String [] values ) {}
    public void raw( java.lang. String m) {}
    public void raw( java . lang . Long n) {}
    public void raw( T /*d*/ [] matrix, String /*arg*/ ... tags) {}
    public @Qual String @Qual [] marks(@Qual("go") String @Qual("test") [] names) {return null;}
    public void marks(List<@Qual("id") Integer> ids) {}
    public void marks(java.lang.@Qual("v") Double n) {}
    public void marks(@Qual("index") int index) {}
    public void marks(String @Qual("id") [] @Qual("id") [] cells) {}
    class Cell<K> {}
}
"#;

#[tokio::test]
async fn java_display_type_comes_from_unannotated_psi_types() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Shape.java"), TYPES)?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    for (name, expected) in [
        (
            "span",
            &[
                "span(String[][] a): String[][][]",
                "span(int[] idx, int[][] choices): Map<String, List<Integer>>",
                "span(int[]... idx): Map<String, List<Integer>>",
            ][..],
        ),
        (
            "select",
            &[
                "select(Map<? super String, ? extends Number> m): List<? extends T[]>",
                "select(Cell<Byte> item): void",
                "select(List<? extends String[]> x): List<? super String>",
                "select(Iterator<?> it): void",
                "select(Entry<K, ? super T> p): void",
            ][..],
        ),
        (
            "raw",
            &[
                "raw(String[] values): void",
                "raw(String m): void",
                "raw(T[] matrix, String... tags): void",
                "raw(Long n): void",
            ][..],
        ),
        (
            "marks",
            &[
                "marks(String[] names): String[]",
                "marks(int index): void",
                "marks(List<Integer> ids): void",
                "marks(String[][] cells): void",
                "marks(Double n): void",
            ][..],
        ),
    ] {
        let q = format!("pads.Shape.{name}");
        let message = calls(&engine, &q, OUT, json!({"depth":0}))
            .await
            .unwrap_err()
            .to_string();
        assert_eq!(message.matches("\n- ").count(), expected.len(), "{message}");
        for item in expected {
            assert!(
                message.contains(&format!("\n- {item} of class pads.Shape (")),
                "{item}\n{message}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn java_query_accepts_the_display_type_or_the_provider_type_verbatim() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Shape.java"), TYPES)?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    for (name, expected) in [
        ("span(String[][])", "span(String[][])"),
        ("span(java.lang.String[][])", "span(String[][])"),
        ("span(int[]...)", "span(int[]...)"),
        ("span(int[], int[][])", "span(int[], int[][])"),
        ("select(Iterator<?>)", "select(Iterator<?>)"),
        ("select(java.util.Iterator<?>)", "select(Iterator<?>)"),
        (
            "select(List<? extends String[]>)",
            "select(List<? extends String[]>)",
        ),
        (
            "select(java.util.List<? extends java.lang.String[]>)",
            "select(List<? extends String[]>)",
        ),
        (
            "select(Map<? super String, ? extends Number>)",
            "select(Map<? super String, ? extends Number>)",
        ),
        ("select(Entry<K, ? super T>)", "select(Entry<K, ? super T>)"),
        ("select(Cell<Byte>)", "select(Cell<Byte>)"),
        (
            "select(pads.Shape<java.util.List<java.lang.String>>.Cell<java.lang.Byte>)",
            "select(Cell<Byte>)",
        ),
        (
            "select(java.util.Map.Entry<K,? super T>)",
            "select(Entry<K, ? super T>)",
        ),
        (
            "select(java.util.Map<? super java.lang.String,? extends java.lang.Number>)",
            "select(Map<? super String, ? extends Number>)",
        ),
        ("raw(T[], java.lang.String...)", "raw(T[], String...)"),
        (
            "marks(java.util.List<java.lang.Integer>)",
            "marks(List<Integer>)",
        ),
        ("raw(String[])", "raw(String[])"),
        ("raw(java.lang.String)", "raw(String)"),
        ("raw(Long)", "raw(Long)"),
        ("raw(T[], String...)", "raw(T[], String...)"),
        ("marks(String[])", "marks(String[])"),
        ("marks(String[][])", "marks(String[][])"),
        ("marks(List<Integer>)", "marks(List<Integer>)"),
        ("marks(Double)", "marks(Double)"),
        ("marks(int)", "marks(int)"),
    ] {
        let q = format!("pads.Shape.{name}");
        let out = calls(&engine, &q, OUT, json!({"depth":0})).await?;
        assert_eq!(
            out,
            format!("└─ + {expected} [filePath=\"Shape.java\", treePath=[]]"),
            "{q}"
        );
    }
    for name in [
        "span(String [][])",
        "span(int[],int[][])",
        "raw(T[], java.lang.String[])",
        "select(java.util.Map.Entry<K, ? super T>)",
        "select(Iterator)",
        "select(List<String[]>)",
        "marks(List<@Qual(\"id\") Integer>)",
        "span(int[][])",
        "span(int []...)",
        "span(int [], int [][])",
        "select(Shape<List<String>>.Cell<Byte>)",
        "select(java.util.Map<? super java.lang.String, ? extends java.lang.Number>)",
        "select(Iterator < ? >)",
        "marks(@Qual String[])",
    ] {
        let q = format!("pads.Shape.{name}");
        assert!(alternatives(&engine, &q).await?.len() > 1, "{q}");
    }
    Ok(())
}
