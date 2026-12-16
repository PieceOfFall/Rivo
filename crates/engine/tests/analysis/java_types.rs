//! Assignments and duplicate declarations with a Java 8 project language level.
use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::fs;

async fn check(body: &str) -> Result<Vec<Value>> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Check.java"),
        format!("class Check {{ {body} }}"),
    )?;
    fs::write(
        root.path().join("pom.xml"),
        r#"<project><modelVersion>4.0.0</modelVersion>
      <groupId>test</groupId><artifactId>sample</artifactId><version>1</version>
      <properties><maven.compiler.source>1.8</maven.compiler.source></properties></project>"#,
    )?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let data = engine
        .call(
            "get_file_problems",
            json!({"filePath":"Check.java","errorsOnly":true}),
            Default::default(),
        )
        .await?;
    Ok(data["errors"].as_array().unwrap().clone())
}

async fn valid(body: &str) -> Result<()> {
    let errors = check(body).await?;
    assert!(errors.is_empty(), "{body} {errors:?}");
    Ok(())
}

#[tokio::test]
async fn scopes_and_erased_array_ranks_are_distinct() -> Result<()> {
    for body in [
        "Object a=new Object(){int f(){return 0;}}; Object b=new Object(){int f(){return 1;}};",
        "void g(){ Object a=new Object(){int id;}; Object b=new Object(){int id;}; }",
        "int id; Object a=new Object(){int id;};",
        "void g(){ { class Local{} } { class Local{} } }",
        "Check(){} void Check(){}",
        "void f(Class<?> a){} void f(Class<?>[] b){} void f(Class<?>[][] c){}",
        "void f(Class<?> a){} void f(Class<?>... b){}",
    ] {
        valid(body).await?;
    }
    Ok(())
}

#[tokio::test]
async fn duplicate_declarations_in_one_scope_remain_errors() -> Result<()> {
    for body in [
        "void f(int a){} void f(int b){}",
        "void f(String a){} void f(java.lang.String b){}",
        "void f(String[] a){} void f(String... b){}",
        "void f(Class<String>[] a){} void f(Class<Integer>[] b){}",
        "Object a=new Object(){void f(){} void f(){}};",
        "int id; int id;",
        "void g(){class Local{} class Local{}}",
    ] {
        let errors = check(body).await?;
        assert!(!errors.is_empty(), "missing declaration error for {body}");
    }
    Ok(())
}

#[tokio::test]
async fn array_components_follow_reference_conversion_and_preserve_ranks() -> Result<()> {
    for body in [
        "String[][] a=new String[8][8];",
        "String[][][] run(){ return new String[1][][]; }",
        "String[][] run(){return new String[][]{{\"a\"}};}",
        "Object[] run(){return new String[3];}",
        "Object[] run(){return new int[3][4];}",
        "Object run(){return new int[3];}",
        "Cloneable[] run(){return new byte[3][];}",
        "CharSequence[][] run(){return new String[2][3];}",
        "class A{} class B extends A{} A[] run(){return new B[2];}",
    ] {
        valid(body).await?;
    }
    for body in [
        "int[][] run(){return new int[3];}",
        "String[] run(){return new String[2][2];}",
        "String[] run(){return new Object[1];}",
        "Object[] run(){return new int[1];}",
        "Object[][] run(){return new int[1][1];}",
        "Integer[] run(){return new int[1];}",
        "long[] run(){return new int[1];}",
    ] {
        let errors = check(body).await?;
        assert_eq!(errors.len(), 1, "{body} {errors:?}");
        assert!(
            errors[0]["description"]
                .as_str()
                .unwrap()
                .contains("Incompatible types")
        );
    }
    Ok(())
}

#[tokio::test]
async fn integral_constant_conversion_is_range_checked_before_boxing() -> Result<()> {
    for body in [
        r"byte run(){return '\n';}",
        "Byte run(){return ':';}",
        r"Byte run(){return '\177';}",
        r"Byte run(){return '\u007F';}",
        "Byte run(){return 127;}",
        "short run(){return -32_768;}",
        "Short run(){return 0x7fff;}",
        "char run(){return 65_535;}",
        "byte run(){return 0xFFFF_FFFF;}",
        "byte run(){return 0b0111_1111;}",
        "byte run(){return 0177;}",
        "byte run(){final int n=4; return n;}",
        "char run(){return 0;}",
    ] {
        valid(body).await?;
    }
    for body in [
        "byte run(){return 128;}",
        "byte run(){return -129;}",
        "Byte run(){return 128;}",
        "byte run(){return 0xff;}",
        "byte run(){return 0b1000_0000;}",
        "short run(){return 32768;}",
        "short run(){return -32769;}",
        "char run(){return -1;}",
        "byte run(){return '中';}",
        "byte run(int n){return n;}",
        "byte run(){int n=4;return n;}",
        "byte run(){final int n=128;return n;}",
        "Long run(){return 1;}",
        "char run(){return 65536;}",
    ] {
        let errors = check(body).await?;
        assert_eq!(errors.len(), 1, "{body} {errors:?}");
    }
    Ok(())
}

#[tokio::test]
async fn mismatch_locations_follow_expression_and_assignment_ranges() -> Result<()> {
    for (body, at) in [
        ("String text=1;", "1"),
        ("String[][] test(){return new String[2];}", "String[2]"),
        ("Object[] test(){return new int[3];}", "new int"),
        ("int n=(\"abc\");", "(\""),
        ("int n=\"abc\".toString();", "toString"),
        ("void test(){ int n=0; n=\"abc\"; }", "n=\""),
        ("void test(int n){n=null;}", "n=null"),
        ("int n; void test(){this.n=true;}", "this.n"),
        ("void test(){String s=\"😀\"; byte b=0; b=128;}", "b=128"),
        ("byte test(){return (127+1);}", "(127"),
        ("byte test(){return ~128;}", "~128"),
        ("byte test(){return (short)128;}", "(short)"),
        ("byte test(){return 1 << 7;}", "1 <<"),
    ] {
        let errors = check(body).await?;
        assert_eq!(errors.len(), 1, "{body} {errors:?}");
        let prefix = format!("class Check {{ {}", &body[..body.find(at).unwrap()]);
        assert_eq!(
            errors[0]["column"],
            1 + prefix.encode_utf16().count(),
            "{body} {errors:?}"
        );
    }
    for body in [
        "void run(int n){ byte v=1; v+=n; }",
        "void run(){ int n=1; n+=5L; }",
        "void run(){ byte v; v=(short)127; }",
        "byte run(){return -1 >>> 25;}",
        "byte run(){return ~127;}",
        "byte run(){return 1 << 32;}",
        "byte run(){return (byte) 255;}",
        "byte run(){return 127+1-2;}",
    ] {
        valid(body).await?;
    }
    Ok(())
}

#[tokio::test]
async fn bounded_generic_erasure_uses_the_leftmost_bound_in_the_right_scope() -> Result<()> {
    for body in [
        "<T extends Number> void run(T n){} void run(Object n){}",
        "<T extends java.util.List<String>> void run(T t){} void run(Object n){}",
        "class Part<T extends Number>{<T extends CharSequence> void f(T s){} void f(Number n){} }",
    ] {
        valid(body).await?;
    }
    for body in [
        "<T extends Number> void run(T n){} void run(Number n){}",
        "<T extends Number & Comparable<T>> void run(T n){} void run(Number n){}",
        "<T extends java.util.List<String>> void run(T t){} void run(java.util.List<Integer> n){}",
        "class Part<T extends Number>{<V extends T> void run(V[] xs){} void run(Number... xs){} }",
    ] {
        assert!(!check(body).await?.is_empty(), "{body}");
    }
    Ok(())
}

#[tokio::test]
async fn fields_and_immediate_array_reads_have_distinct_type_locations() -> Result<()> {
    for (body, offset) in [
        ("int n; byte run(){return this.n;}", "n;}"),
        ("String run(){return new int[]{1}[0];}", "new int"),
        ("String run(){return new String[2][3][4][0];}", "String[2]"),
    ] {
        let errors = check(body).await?;
        assert_eq!(errors.len(), 1, "{body} {errors:?}");
        let prefix = format!("class Check {{ {}", &body[..body.rfind(offset).unwrap()]);
        assert_eq!(
            errors[0]["column"],
            prefix.encode_utf16().count() + 1,
            "{body} {errors:?}"
        );
    }
    valid("int run(){return new int[]{1}[0];}").await?;
    Ok(())
}

#[tokio::test]
async fn generic_callbacks_and_array_parameters_retain_their_dimensions() -> Result<()> {
    for body in [
        "interface Run<T>{T go();} <T> T execute(Run<T> task){return task.go();} Run<int[]> callback(){return null;} int[] result=execute(callback());",
        "interface Run<T>{T go();} <T> T execute(Run<T> task){return task.go();} int[][] result=execute((Run<int[][]>) ()->new int[0][]);",
        "<T> T value(T t){return t;} int[] result=value(new int[]{1});",
        "<T> T value(T t){return t;} Integer number=value(123);",
        "<T> T first(T[] items){return items[0];} int[] result=first(new int[1][2]);",
    ] {
        valid(body).await?;
    }
    let bad = check("<T> T first(T[] items){return items[0];} String result=first(new int[1][2]);")
        .await?;
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(
        bad[0]["description"]
            .as_str()
            .unwrap()
            .contains("Found: 'int[]'"),
        "{bad:?}"
    );
    Ok(())
}

#[tokio::test]
async fn narrowing_follows_final_integral_operands_and_java_shift_masks() -> Result<()> {
    for body in [
        "byte run(){ final int n=12; return n+5; }",
        "byte run(){ final int n=31; final int size=1<<n; return (size>>>n)+1; }",
        "Byte run(){ final int n=60; final int a=n*2; return a+7; }",
        "short run(){ final int n=2147483647; return n+n; }",
        "char run(){ final int n=-32; return ~n; }",
        "static final int BASE=12; byte run(){return BASE*10-1;}",
        "byte run(){final char n='a'; return -n+2;}",
    ] {
        valid(body).await?;
    }
    for body in [
        "byte run(){final int n=123; return n+5;}",
        "byte run(){final int n=7; return 1<<n;}",
        "byte run(int p){return p+1;}",
        "Byte run(){final Integer n=2;return n+1;}",
        "byte run(){int n=12; return n+5;}",
        "char run(){final int n=65535;return n+1;}",
    ] {
        let errors = check(body).await?;
        assert!(
            errors.iter().any(|e| e["description"]
                .as_str()
                .unwrap()
                .starts_with("Incompatible types")),
            "{body} {errors:?}"
        );
    }
    Ok(())
}
