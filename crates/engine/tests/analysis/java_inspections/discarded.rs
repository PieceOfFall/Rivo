//! Result-use inspections must resolve the selected declaration, including
//! typed lambdas. An unrelated user method can have a mutating implementation.
use super::{findings, workspace};
use anyhow::{Result, ensure};

async fn inspect(body: &str, members: &str) -> Result<Vec<String>> {
    let code = format!(
        "package tester; public class ResultUse {{\npublic static void main(String[] args) {{\n{body}\n}}\n{members}\n}}"
    );
    let (_root, engine) = workspace(&[
        ("ResultUse.java", &code),
        (
            "Contract.java",
            "package org.jetbrains.annotations; public @interface Contract {boolean pure() default false;}",
        ),
        (
            "CheckReturnValue.java",
            "package javax.annotation; public @interface CheckReturnValue{}",
        ),
    ])?;
    let rows = findings(&engine, "ResultUse", "warning").await?;
    ensure!(
        !rows.iter().any(|p| p["severity"] == "ERROR"),
        "{body}: {rows:?}"
    );
    let mut actual = vec![];
    for row in rows
        .iter()
        .filter(|p| p["inspectionId"] == "IgnoreResultOfCall")
    {
        let description = row["description"].as_str().unwrap();
        let name = description
            .strip_prefix("Result of '")
            .and_then(|s| s.strip_suffix("()' is ignored"))
            .unwrap();
        let col = row["column"].as_u64().unwrap() as usize;
        let line = row["lineText"].as_str().unwrap();
        let method = name.rsplit_once('.').unwrap().1;
        let suffix = String::from_utf16(&line.encode_utf16().skip(col - 1).collect::<Vec<_>>())?;
        ensure!(suffix.starts_with(method), "{row:?}");
        assert_eq!(row["severity"], "WARNING");
        actual.push(name.to_owned());
    }
    Ok(actual)
}

#[tokio::test]
async fn java8_discarded_calls_use_the_declaring_platform_class() -> Result<()> {
    for (body, name) in [
        ("args[0].trim();", "String.trim"),
        (
            "String s=args[0]; s.trim().substring(0);",
            "String.substring",
        ),
        ("args[0].chars();", "CharSequence.chars"),
        ("String s=args[0]; /*😀*/ s.length();", "String.length"),
        ("((Object)args[0]).hashCode();", "Object.hashCode"),
        ("java.util.Arrays.asList(args).size();", "List.size"),
        (
            "java.util.Arrays.asList(args).stream();",
            "Collection.stream",
        ),
        (
            "java.util.Arrays.stream(args).map(String::trim);",
            "Stream.map",
        ),
        (
            "new StringBuilder(args[0]).substring(1);",
            "AbstractStringBuilder.substring",
        ),
        (
            "java.util.Optional.ofNullable(args[0]).isPresent();",
            "Optional.isPresent",
        ),
        ("Integer.parseInt(args[0]);", "Integer.parseInt"),
        ("Math.min(args.length,2);", "Math.min"),
        ("new java.io.File(args[0]).delete();", "File.delete"),
    ] {
        let actual = inspect(body, "").await?;
        ensure!(actual == [name], "{body}: expected {name}, got {actual:?}");
    }
    Ok(())
}

#[tokio::test]
async fn java8_a_consumer_discards_the_result_while_a_function_returns_it() -> Result<()> {
    for body in [
        "java.util.function.Consumer<String> c=s->s.trim(); c.accept(args[0]);",
        "java.util.function.Consumer<String> c=s->{s.trim();}; c.accept(args[0]);",
        "Runnable r=()->args[0].trim();r.run();",
    ] {
        let actual = inspect(body, "").await?;
        ensure!(actual == ["String.trim"], "{body}: {actual:?}");
    }
    for body in [
        "java.util.function.Function<String,String> f=s->s.trim(); f.apply(args[0]);",
        "java.util.function.Function<String,String> f=s->{return s.trim();}; f.apply(args[0]);",
        "java.util.function.Supplier<String> f=()->args[0].trim(); f.get();",
        "java.util.function.Supplier<String> f=()->{return args[0].trim();}; f.get();",
        "String s=args[0].trim();System.out.print(s);",
        "String s=args[0];s=s.trim();System.out.print(s);",
    ] {
        let actual = inspect(body, "").await?;
        ensure!(actual.is_empty(), "{body}: {actual:?}");
    }
    let body = "java.util.function.Function<String,String> f=\
                s->{s.length();return s.trim();}; f.apply(args[0]);";
    let actual = inspect(body, "").await?;
    ensure!(actual == ["String.length"], "{body}: {actual:?}");
    Ok(())
}

#[tokio::test]
async fn ignored_result_excludes_effects_validators_and_shadowed_apis() -> Result<()> {
    for body in [
        "new StringBuilder().append(args[0]);",
        "java.util.Objects.requireNonNull(args[0]);",
        "java.util.Arrays.asList(args).set(0,\"x\");",
        "java.util.Arrays.stream(args).forEach(System.out::print);",
        "java.util.Optional.ofNullable(args[0]).ifPresent(System.out::print);",
        "System.nanoTime();",
        "try{Integer.parseInt(args[0]);}catch(NumberFormatException ex){return;}",
        "//noinspection ResultOfMethodCallIgnored\nargs[0].trim();",
    ] {
        let actual = inspect(body, "").await?;
        ensure!(actual.is_empty(), "{body}: {actual:?}");
    }
    let actual=inspect("new Text().trim();Math.min(0,1);","static class Text{int n;int trim(){return n++;}} static class Math{static int n;static int min(int a,int b){return n++;}}").await?;
    ensure!(actual.is_empty(), "{actual:?}");
    Ok(())
}

#[tokio::test]
async fn java8_application_contracts_select_the_exact_non_void_overload() -> Result<()> {
    let actual=inspect("clean(args[0]);clean(42);read();",
        "@org.jetbrains.annotations.Contract(pure=true) static String clean(String s){return s.trim();}static int sum;static int clean(int n){return sum+=n;} @javax.annotation.CheckReturnValue static int read(){return sum;}").await?;
    assert_eq!(actual, ["ResultUse.clean", "ResultUse.read"]);
    Ok(())
}

#[tokio::test]
async fn a_method_local_class_shadows_java_lang_only_within_its_scope() -> Result<()> {
    let rows=inspect("{ class Math { int abs(int n){return n;} } new Math().abs(args.length); } Math.abs(args.length);","").await?;
    assert_eq!(rows, ["Math.abs"]);
    let rows = inspect(
        "class Text{ int length(){return args.length;} } new Text().length();",
        "",
    )
    .await?;
    assert_eq!(rows, ["Text.length"]);
    Ok(())
}

#[tokio::test]
async fn only_proven_read_accessors_trigger_without_an_explicit_contract() -> Result<()> {
    let rows=inspect("new Text().get(); new Text().advance(); new Text().synchronizedRead(); new Text().compute();",
    "static class Text {int n;int get(){return this.n;} int advance(){return n++;} synchronized int synchronizedRead(){return n;} int compute(){return advance();}}").await?;
    assert_eq!(rows, ["Text.get"]);
    let rows = inspect("//noinspection IgnoreResultOfCall\nargs[0].trim();", "").await?;
    assert_eq!(rows, ["String.trim"]);
    Ok(())
}

#[tokio::test]
async fn arrays_can_be_output_arguments_and_switch_expressions_consume_their_arms() -> Result<()> {
    let rows=inspect("java.util.List<String> values=java.util.Arrays.asList(args);values.toArray(args);values.toArray();","").await?;
    assert_eq!(rows, ["List.toArray"]);
    let source = r#"class Select{
    String result(int x, String s) {
        return switch(x) {case 1 -> s.trim(); default -> s.substring(1);};
    }
    void ignored(int x,String s) {
        switch(x) {case 1 -> s.trim(); default -> { s.substring(1); }}
    }
}"#;
    let root = tempfile::tempdir()?;
    std::fs::write(
        root.path().join("pom.xml"),
        "<project><artifactId>switch</artifactId><properties><java.version>21</java.version></properties></project>",
    )?;
    std::fs::create_dir_all(root.path().join("src/tester"))?;
    std::fs::write(root.path().join("src/tester/Select.java"), source)?;
    let engine = rivo_engine::Engine::new(&[root.path().to_owned()], Default::default())?;
    let rows = findings(&engine, "Select", "warning").await?;
    let lines = rows
        .iter()
        .filter(|p| p["inspectionId"] == "IgnoreResultOfCall")
        .map(|p| p["line"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(lines, [6, 6], "{rows:?}");
    Ok(())
}

#[tokio::test]
async fn result_candidate_filter_preserves_class_contracts_and_static_import_shadowing()
-> Result<()> {
    let code = r#"package tester;
import static java.lang.Math.abs;
class Checks{
    static int value;
    static int abs(int x){return value+=x;}
    static void main(String[] args){
        abs(args.length);
        Output.lookup(3);
        Output.record("x");
        Output.mark();
        Character.toChars(65,new char[2],0);
        Character.toChars(65);
    }
}
@javax.annotation.CheckReturnValue
class Output{
    static int lookup(int x){return x;}
    @com.google.errorprone.annotations.CanIgnoreReturnValue
    static int record(String x){return Checks.value+=x.length();}
    static void mark(){Checks.value++;}
}"#;
    let (_root, engine) = workspace(&[("Checks.java", code)])?;
    let rows = findings(&engine, "Checks", "strong_warning").await?;
    let ignored: Vec<_> = rows
        .iter()
        .filter(|r| r["inspectionId"] == "IgnoreResultOfCall")
        .map(|r| r["description"].as_str().unwrap())
        .collect();
    assert_eq!(
        ignored,
        [
            "Result of 'Output.lookup()' is ignored",
            "Result of 'Character.toChars()' is ignored"
        ],
        "{rows:?}"
    );
    Ok(())
}
