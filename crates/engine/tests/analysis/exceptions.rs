//! Error reporting through both IDEA-compatible diagnostics tools.
use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

fn fixture(text: &str) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Check.java"), text)?;
    fs::write(
        dir.path().join("pom.xml"),
        "<project><modelVersion>4.0.0</modelVersion><groupId>p</groupId><artifactId>check</artifactId><version>1</version><properties><maven.compiler.release>8</maven.compiler.release></properties></project>",
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    Ok((dir, engine))
}

async fn errors(engine: &Arc<Engine>) -> Result<Vec<Value>> {
    let v = engine
        .call(
            "get_file_problems",
            json!({"filePath":"Check.java","errorsOnly":true}),
            Default::default(),
        )
        .await?;
    Ok(v["errors"].as_array().unwrap().clone())
}

async fn check(body: &str, want: &[(&str, &str)]) -> Result<()> {
    let text = format!("package p;\nclass Check {{\n    {body}\n}}\n");
    let (_root, e) = fixture(&text)?;
    let got = errors(&e).await?;
    assert_eq!(got.len(), want.len(), "{body} {got:?}");
    for (actual, (at, message)) in got.iter().zip(want) {
        let line = actual["line"].as_u64().unwrap() as usize;
        let column = actual["column"].as_u64().unwrap() as usize;
        let text = text.lines().nth(line - 1).unwrap();
        let rest = String::from_utf16(&text.encode_utf16().skip(column - 1).collect::<Vec<_>>())?;
        assert!(rest.starts_with(at), "{body} {actual}");
        assert_eq!(actual["description"], *message, "{body} {actual}");
    }
    Ok(())
}

#[tokio::test]
async fn explicit_throws_and_source_calls_respect_hierarchy_and_selected_overload() -> Result<()> {
    let io = "Unhandled exception: java.io.IOException";
    check(
        "void run(){throw new java.io.IOException();}",
        &[("throw", io)],
    )
    .await?;
    check(
        "void run(Exception e){throw e;}",
        &[("throw", "Unhandled exception: java.lang.Exception")],
    )
    .await?;
    check(
        "static class Problem extends Exception {} void run(){throw new Problem();}",
        &[("throw", "Unhandled exception: p.Check.Problem")],
    )
    .await?;
    check("void load(int n) throws java.io.IOException {} void load(String s) {} void run(){load(\"x\");load(3);}", &[("load(3)",io)]).await?;
    check(
        "void api() throws java.io.IOException,java.sql.SQLException {} void run(){api();}",
        &[(
            "api()",
            "Unhandled exceptions: java.io.IOException, java.sql.SQLException",
        )],
    )
    .await?;
    check(
        "void run(){throw new Object();}",
        &[(
            "Object",
            "Incompatible types. Found: 'java.lang.Object', required: 'java.lang.Throwable'",
        )],
    )
    .await?;
    for body in [
        "void run() throws Exception { throw new java.io.EOFException(); }",
        "void run(){throw new IllegalStateException();}",
        "static class Fault extends RuntimeException {} void run(){throw new Fault();}",
        "void run(){throw new Error();}",
        "void run(){throw null;}",
        "void run(Unknown x){x.perform();}",
    ] {
        check(body, &[]).await?;
    }
    Ok(())
}

#[tokio::test]
async fn changes_to_external_throws_clauses_invalidate_cached_diagnostics() -> Result<()> {
    let (root, e) = fixture("class Check { void run(){ Library.read(); } }")?;
    let lib = root.path().join("Library.java");
    for exception in [
        "java.io.IOException",
        "RuntimeException",
        "java.sql.SQLException",
    ] {
        fs::write(
            &lib,
            format!("class Library {{ static void read() throws {exception} {{}} }}"),
        )?;
        let result = e
            .call(
                "lint_files",
                json!({"files":["Check.java"],"min_severity":"error"}),
                Default::default(),
            )
            .await?;
        let rows = result["items"].as_array().unwrap();
        if exception == "RuntimeException" {
            assert!(rows.is_empty(), "{result}");
        } else {
            assert_eq!(
                rows[0]["problems"][0]["description"],
                format!("Unhandled exception: {exception}"),
                "{result}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn platform_methods_and_constructors_use_real_java8_declared_exceptions() -> Result<()> {
    check(
        "void run(){Thread.sleep(1L);}",
        &[(
            "sleep",
            "Unhandled exception: java.lang.InterruptedException",
        )],
    )
    .await?;
    check(
        "void run(){new java.io.FileInputStream(\"x\");}",
        &[(
            "java.io.FileInputStream",
            "Unhandled exception: java.io.FileNotFoundException",
        )],
    )
    .await?;
    check(
        "int run(java.io.InputStream s){return s.read();}",
        &[("read", "Unhandled exception: java.io.IOException")],
    )
    .await?;
    check(
        "byte[] run(String s){return s.getBytes(\"UTF-8\");}",
        &[(
            "getBytes",
            "Unhandled exception: java.io.UnsupportedEncodingException",
        )],
    )
    .await?;
    for body in [
        "byte[] run(String s){return s.getBytes(java.nio.charset.StandardCharsets.UTF_8);}",
        "int run(java.io.ByteArrayInputStream s){return s.read();}",
        "void run() throws Exception {Thread.sleep(1);}",
        "static class Thread {static void sleep(long n){}} void run(){Thread.sleep(3);}",
    ] {
        check(body, &[]).await?;
    }
    Ok(())
}

#[tokio::test]
async fn inherited_platform_calls_and_user_overrides_keep_their_own_contract() -> Result<()> {
    let interrupted = "Unhandled exception: java.lang.InterruptedException";
    for body in [
        "void run(Object lock){lock.wait(15L);}",
        "void run(String lock){lock.wait(15L);}",
        "static class Lock{} void run(Lock lock){lock.wait(15L);}",
        "void run(){wait();}",
        "void run(){this.wait(15L,5);}",
    ] {
        check(body, &[("wait", interrupted)]).await?;
    }
    check(
        "static class Lock{void wait(String s){}} void run(Lock lock){lock.wait(\"\");}",
        &[],
    )
    .await?;
    check("static class Stream extends java.io.InputStream{public int read(){return 1;}} void run(Stream a){a.read();a.close();}", &[("close","Unhandled exception: java.io.IOException")]).await?;
    Ok(())
}

#[tokio::test]
async fn catches_rethrows_finally_and_resource_boundaries() -> Result<()> {
    check(
        "void run(){try {} catch(java.io.IOException e) {}}",
        &[(
            "java.io.IOException",
            "Exception 'java.io.IOException' is never thrown in the corresponding try block",
        )],
    )
    .await?;
    check("void run(){try {throw new java.io.IOException();} catch(Exception e){} catch(java.io.IOException e){}}",
        &[("java.io.IOException","Exception 'java.io.IOException' has already been caught")]).await?;
    check("void run(){try {throw new java.io.IOException();} catch(Exception | java.io.IOException e){}}",
        &[("java.io.IOException","Types in multi-catch must be disjoint: 'java.io.IOException' is a subclass of 'java.lang.Exception'")]).await?;
    check(
        "void run(){try(java.io.StringWriter out = new java.io.StringWriter()) {}}",
        &[(
            "java.io.StringWriter",
            "Unhandled exception from auto-closeable resource: java.io.IOException",
        )],
    )
    .await?;
    for body in [
        "void run() throws java.io.IOException {try {throw new java.io.IOException();} catch(Exception e){throw e;}}",
        "void run(){try {throw new Exception();} finally {return;}}",
        "void run(){try {try {Thread.sleep(1);} finally {}} catch(InterruptedException e){}}",
        "void run(){try(java.io.FileInputStream in = new java.io.FileInputStream(\"x\")){} catch(java.io.IOException e){}}",
        "void run(){try {External.load();}catch(java.io.IOException ignored){}}",
    ] {
        check(body, &[]).await?;
    }
    Ok(())
}

#[tokio::test]
async fn lambda_and_reference_check_their_own_functional_contract() -> Result<()> {
    check(
        "void run() throws Exception {Runnable r=()->Thread.sleep(1L);}",
        &[(
            "sleep",
            "Unhandled exception: java.lang.InterruptedException",
        )],
    )
    .await?;
    check(
        "void load() throws Exception {} Runnable run(){return this::load;}",
        &[("load", "Unhandled exception: java.lang.Exception")],
    )
    .await?;
    check("static class Job implements Runnable {public void run() throws Exception {}}",
        &[("Exception","'run()' in 'p.Check.Job' clashes with 'run()' in 'java.lang.Runnable'; overridden method does not throw 'java.lang.Exception'")]).await?;
    check("java.util.concurrent.Callable<String> run(){return () -> {Thread.sleep(1L);return \"ok\";};}",&[]).await?;
    Ok(())
}

#[tokio::test]
async fn type_variables_and_supplier_return_types_narrow_thrown_types() -> Result<()> {
    for source in ["java.io.IOException::new", "()->new java.io.IOException()"] {
        check(
            &format!("void run(){{java.util.Optional.of(1).orElseThrow({source});}}"),
            &[("orElseThrow", "Unhandled exception: java.io.IOException")],
        )
        .await?;
    }
    for source in [
        "IllegalStateException::new",
        "()->new IllegalArgumentException()",
    ] {
        check(
            &format!("void run(){{java.util.Optional.of(1).orElseThrow({source});}}"),
            &[],
        )
        .await?;
    }
    check(
        "<T extends Exception> void run(T t) {throw t;}",
        &[("throw", "Unhandled exception: T")],
    )
    .await?;
    check(
        "<T extends Exception> void run(T t) throws T {throw t;}",
        &[],
    )
    .await?;
    check(
        "<T extends Exception> void run(T t) throws Exception {throw t;}",
        &[],
    )
    .await?;
    check("<T extends RuntimeException> void run(T t) {throw t;}", &[]).await?;
    check("<T extends Exception> void raise(T t) throws T {throw t;} void run(){ raise(new java.io.IOException()); }", &[("raise(new","Unhandled exception: java.io.IOException")]).await?;
    Ok(())
}

#[tokio::test]
async fn platform_references_and_constructor_lambdas_use_sam_input_types() -> Result<()> {
    check(
        "java.util.function.Consumer<Long> run(){return Thread::sleep;}",
        &[(
            "sleep",
            "Unhandled exception: java.lang.InterruptedException",
        )],
    )
    .await?;
    check("java.util.function.Function<String,java.io.FileInputStream> run(){return java.io.FileInputStream::new;}",
        &[("new;","Unhandled exception: java.io.FileNotFoundException")]).await?;
    for body in [
        "java.util.function.Supplier<Integer> run(java.io.InputStream s){return s::read;}",
        "java.util.function.ToIntFunction<java.io.InputStream> run(){return java.io.InputStream::read;}",
    ] {
        check(
            body,
            &[("read;", "Unhandled exception: java.io.IOException")],
        )
        .await?;
    }
    check("interface Read{int read() throws java.io.IOException;} Read run(java.io.InputStream s){return s::read;}",&[]).await?;
    check(
        "void run(){Thread t=new Thread(()->Thread.sleep(1L));}",
        &[(
            "sleep",
            "Unhandled exception: java.lang.InterruptedException",
        )],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn initializer_blocks_and_constructor_chains_enforce_exception_contracts() -> Result<()> {
    for body in ["static { Thread.sleep(2); }", "{ Thread.sleep(2); }"] {
        check(
            body,
            &[(
                "sleep",
                "Unhandled exception: java.lang.InterruptedException",
            )],
        )
        .await?;
    }
    check(
        "Object stream = new java.io.FileInputStream(\"x\");",
        &[(
            "java.io.FileInputStream",
            "Unhandled exception: java.io.FileNotFoundException",
        )],
    )
    .await?;
    check(
        "Object stream = new java.io.FileInputStream(\"x\"); Check() throws java.io.IOException {}",
        &[],
    )
    .await?;
    let ex = "Unhandled exception: java.lang.Exception";
    check(
        "static class P { P() throws Exception{} } static class Q extends P {Q(){super();}}",
        &[("super", ex)],
    )
    .await?;
    check("static class P { P() throws Exception{} } static class Q extends P {Q() throws Exception {super();}}", &[]).await?;
    check(
        "Check(int n) throws Exception{} Check(){this(3);}",
        &[("this", ex)],
    )
    .await?;
    check(
        "Check(int n) throws Exception{} Check(String s){} Check(){this(\"ok\");}",
        &[],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn generic_throws_follow_the_instantiated_interface_on_calls_and_lambdas() -> Result<()> {
    let interface = "interface Read<E extends Exception> { void read() throws E; }";
    check(
        &format!("{interface} void run(Read<java.io.IOException> reader){{reader.read();}}"),
        &[("read();", "Unhandled exception: java.io.IOException")],
    )
    .await?;
    check(&format!("{interface} Read<java.io.IOException> start(){{return ()->{{throw new java.sql.SQLException();}};}}"),
          &[("throw","Unhandled exception: java.sql.SQLException")]).await?;
    check(&format!("{interface} Read<java.io.IOException> start(){{return ()->{{throw new java.io.IOException();}};}}"), &[]).await?;
    Ok(())
}

#[tokio::test]
async fn report_independent_errors_but_skip_cascades_within_an_expression_or_handler() -> Result<()>
{
    let io = "Unhandled exception: java.io.IOException";
    let read = ("read()", io);
    check(
        "void use(int i) throws Exception {} void run(java.io.InputStream s){use(s.read());}",
        &[read],
    )
    .await?;
    check(
        "void use(int a,int b){} void run(java.io.InputStream s){use(s.read(),s.read());}",
        &[read, read],
    )
    .await?;
    check(
        "void run(){try{throw new java.io.IOException();}catch(java.sql.SQLException e){}}",
        &[("throw", io)],
    )
    .await?;
    check("void run(){try{throw new java.io.IOException();}catch(java.io.IOException | Exception e){}}",
        &[("java.io.IOException |","Types in multi-catch must be disjoint: 'java.io.IOException' is a subclass of 'java.lang.Exception'")]).await?;
    check("void run(){try{java.io.FileInputStream in=new java.io.FileInputStream(\"x\");in.read();}catch(Exception e){throw e;}}", &[("throw",io)]).await?;
    check(
        "void run(){try{unknown();}catch(Throwable e){throw e;}}",
        &[],
    )
    .await?;
    Ok(())
}
