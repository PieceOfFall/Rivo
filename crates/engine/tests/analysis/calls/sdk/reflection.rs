//! The RMI stub looks up real Java APIs in its static initializer.
//! JDK 8 uses a cached class$ field. New SDKs use literal class constants.
use super::{Config, Engine, IN, Result, calls, fs, json};

const SOURCE: &str = r#"package client;
interface Sink extends AutoCloseable { void close(); }
class Writer implements Sink {
    public void close() {}
    public void close(String reason) {}
}
class Unrelated { public void close() {} }
class FileSink implements java.io.Closeable { public void close() {} }
class Use {
    void call(Writer writer) { writer.close(); }
    void api(javax.management.remote.rmi.RMIConnection connection) throws Exception {
        connection.getDefaultDomain(null);
    }
}
"#;

fn has_rmi() -> bool {
    rivo_toolchain::jdk::java_home().is_some_and(|home| {
        home.join("jre/lib/rt.jar").is_file()
            || home.join("jmods/java.management.rmi.jmod").is_file()
            || (home.join("lib/modules").is_file()
                && fs::read_to_string(home.join("release")).is_ok_and(|release| {
                    release
                        .lines()
                        .filter_map(|line| line.strip_prefix("MODULES="))
                        .any(|names| {
                            names
                                .trim_matches('"')
                                .split_whitespace()
                                .any(|module| module == "java.management.rmi")
                        })
                }))
    })
}

#[tokio::test]
async fn sdk_class_literal_references_reach_only_the_overridden_contract() -> Result<()> {
    if !has_rmi() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Use.java"), SOURCE)?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for (name, expected) in [
        ("client.Unrelated.close", 0),
        ("client.FileSink.close", 1),
        ("client.Writer.close(String)", 0),
        ("client.Writer.close()", 1),
        ("client.Sink.close", 1),
        ("java.lang.AutoCloseable.close()", 1),
        (
            "javax.management.remote.rmi.RMIConnection.fetchNotifications",
            1,
        ),
        (
            "javax.management.remote.rmi.RMIConnection.addNotificationListeners",
            1,
        ),
        (
            "javax.management.remote.rmi.RMIConnection.getDefaultDomain",
            1,
        ),
        (
            "javax.management.remote.rmi.RMIConnection.getConnectionId",
            1,
        ),
    ] {
        let tree = calls(
            &engine,
            name,
            IN,
            json!({"depth":1, "maxChildren":500, "timeout":60000}),
        )
        .await?;
        if name == "client.FileSink.close" {
            let explicit = tree
                .lines()
                .find(|line| line.contains("java.io.FileDescriptor.closeAll(Closeable)"))
                .expect("explicit resource owner");
            assert!(!explicit.contains("usages"), "{explicit}");
            assert!(
                tree.contains("java.nio.file.Files.asUncheckedRunnable(Closeable)"),
                "{tree}"
            );
            assert!(!tree.contains("lambda$asUncheckedRunnable"), "{tree}");
            assert!(
                !tree.contains("PollingWatchService.PollingWatchKey.poll()"),
                "{tree}"
            );
        }
        if name.starts_with("javax.management.remote.") {
            let home = rivo_toolchain::jdk::java_home().unwrap();
            if home.join("src.zip").is_file() || home.join("lib/src.zip").is_file() {
                assert!(!tree.contains(".class\""), "{tree}");
            }
        }
        let stubs: Vec<_> = tree
            .lines()
            .filter(|l| l.contains(r#"["javax.management.remote.rmi.RMIConnectionImpl_Stub"]"#))
            .collect();
        assert_eq!(
            stubs.len(),
            expected,
            "{name}: {}",
            tree.chars().take(600).collect::<String>()
        );
        for line in stubs {
            assert!(line.contains("!/") && !line.contains("usages"), "{line}");
        }
    }
    let enhanced = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let tree = enhanced
        .call(
            "get_call_hierarchy",
            json!({"symbolFqn":"client.Writer.close()", "analysisKind": IN, "depth":1}),
            Default::default(),
        )
        .await?;
    assert_eq!(tree["children"].as_array().unwrap().len(), 1, "{tree}");
    assert_eq!(tree["children"][0]["symbol"], "client.Use.call(Writer)");
    Ok(())
}

#[tokio::test]
async fn homonymous_project_interface_does_not_inherit_sdk_readers() -> Result<()> {
    if !has_rmi() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Shadow.java"),
        "package shadow; interface AutoCloseable { void close(); } class Own implements AutoCloseable { public void close() {} }",
    )?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let own = calls(&engine, "shadow.Own.close", IN, json!({"depth":1})).await?;
    assert_eq!(own.lines().count(), 1, "{own}");
    for owner in ["java.lang.AutoCloseable", "shadow.AutoCloseable"] {
        let message = calls(
            &engine,
            &format!("{owner}.close()"),
            IN,
            json!({"depth":0, "timeout":60000}),
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(message.starts_with("Ambiguous symbolFqn"), "{message}");
        assert!(
            message.contains("  symbolFqn: java.lang.AutoCloseable.close()"),
            "{message}"
        );
        assert!(
            message.contains("  symbolFqn: shadow.AutoCloseable.close()"),
            "{message}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn sdk_initializer_method_handle_references_follow_object_overrides() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    if rivo_toolchain::jdk::major(&home) != Some(21)
        || !home.join("lib/src.zip").is_file()
        || !super::sdk()
    {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Key.java"),
        r#"package sample;
class Key {
    public int hashCode() {return 7;}
    public int hashCode(int n) {return n;}
}"#,
    )?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for (name, count) in [
        ("sample.Key.hashCode(int)", 0),
        ("sample.Key.hashCode()", 1),
    ] {
        let tree = calls(
            &e,
            name,
            IN,
            json!({"depth":1,"maxChildren":1000,"maxNodes":2000,"timeout":90000}),
        )
        .await?;
        if home.join("jmods/jdk.compiler.jmod").is_file() {
            assert_eq!(
                tree.matches(
                    r#"treePath=["com.sun.tools.javac.launcher.Main.MemoryClassLoader.PROTOCOL"]"#
                )
                .count(),
                count,
                "{name}"
            );
            assert!(!tree.contains("Main.MemoryClassLoader(Map<"), "{name}");
        }
        assert_eq!(
            tree.matches(r#"treePath=["java.lang.runtime.ObjectMethods"]"#)
                .count(),
            count,
            "{name}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn contract_search_uses_sdk_expression_types_before_jvm_erasure() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    if rivo_toolchain::jdk::major(&home) != Some(21)
        || !home.join("lib/src.zip").is_file()
        || !super::sdk()
    {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Key.java"),
        r#"package sample;
class Key {
    public int hashCode() {return 7;}
    public boolean equals(Object o) {return o == this;}
    public String toString() {return "";}
}"#,
    )?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let mut mistakes = Vec::new();
    for (method, expected, excluded) in [
        (
            "hashCode()",
            "SplitConstantPool.findPrimitiveEntry(int, T)",
            &[
                "Flow.BindingPattern.hashCode()",
                "HashCodeVisitor.visitClassType(ClassType, Void)",
                "anonymous PrivilegedAction.run()",
            ][..],
        ),
        (
            "equals(Object)",
            "SplitConstantPool.findPrimitiveEntry(int, T)",
            &[
                "ClassSymbol.isPermittedSubclass(Symbol)",
                "Check.checkDefaultConstructor(",
                "TransPatterns.handleSwitch(",
                "generic.InstructionComparator\"]",
                "Var(String, Class<?>, 1Var)",
            ],
        ),
        (
            "toString()",
            "ClassSpecializer.SpeciesData.toString()",
            &[
                "com.sun.tools.classfile.Signature.getReturnType(ConstantPool)",
                "Http1Request(HttpRequestImpl, Http1Exchange<?>)",
                "anonymous PrivilegedAction.run()",
            ],
        ),
    ] {
        let tree = calls(
            &e,
            &format!("sample.Key.{method}"),
            IN,
            json!({"depth":1,"maxChildren":1000,"maxNodes":2000,"timeout":90000}),
        )
        .await?;
        if method == "toString()" {
            let examples = tree
                .lines()
                .filter(|row| {
                    row.contains("/MethodHandle.java") && row.contains("._$$jshell_holder_method$$")
                })
                .count();
            assert_eq!(examples, 10, "SDK Java statement callers");
        }
        if !tree.contains(expected) {
            mistakes.push(format!("{method} missing {expected}"));
        }
        for extra in excluded {
            if tree.contains(extra) {
                mistakes.push(format!("{method} has {extra}"));
            }
        }
    }
    assert!(mistakes.is_empty(), "{mistakes:#?}");
    Ok(())
}
