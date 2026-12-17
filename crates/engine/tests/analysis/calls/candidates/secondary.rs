//! One JDK 8 source file can declare several unrelated top-level owners.
use super::{Config, Engine, IN, OUT, Result, alternatives, calls, fs, json};
use rivo_toolchain::jdk::java_home;

#[tokio::test]
async fn sdk_sibling_owners_keep_their_own_identity_and_attached_source() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    if !home.join("jre/lib/rt.jar").is_file() || !home.join("src.zip").is_file() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Marker.java"), "class Marker {}")?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for (q, path) in [
        ("java.util.TaskQueue.add(TimerTask)", "java/util/Timer.java"),
        ("java.util.TimerThread.mainLoop()", "java/util/Timer.java"),
        (
            "java.lang.SystemClassLoaderAction.run()",
            "java/lang/ClassLoader.java",
        ),
        (
            "java.io.FilePermissionCollection.add(Permission)",
            "java/io/FilePermission.java",
        ),
    ] {
        let tree = calls(&e, q, OUT, json!({"depth":0})).await?;
        assert!(tree.contains(&format!("src.zip!/{path}")), "{q} {tree}");
    }
    let tree = calls(
        &e,
        "java.util.TaskQueue.add(TimerTask)",
        IN,
        json!({"depth":1}),
    )
    .await?;
    assert!(
        tree.contains("sched(TimerTask, long, long)") && tree.contains("java/util/Timer.java"),
        "{tree}"
    );
    for (q, expected) in [
        ("java.util.TaskQueue.fix", "fixDown(int k)"),
        ("java.util.SubList.add", "add(int index, E element)"),
    ] {
        let message = calls(&e, q, OUT, json!({"depth":0}))
            .await
            .unwrap_err()
            .to_string();
        assert!(message.contains(expected), "{message}");
    }
    // A constructor emitted only in bytecode must not turn into an
    // implicit project constructor when its declaring file is attached.
    for owner in ["java.util.TaskQueue", "java.io.FilePermissionCollection"] {
        let err = calls(&e, owner, OUT, json!({"depth":0}))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("Pass a callable FQN"), "{owner} {err}");
    }
    if home.join("jre/lib/ext/sunpkcs11.jar").is_file() {
        let name = "sun.security.pkcs11.ConstructKeys.construct";
        let message = calls(&e, name, OUT, json!({"depth":0}))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("constructPrivateKey(byte[] encodedKey, String encodedKeyAlgorithm)"),
            "{message}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn wide_sdk_names_keep_overloads_and_filter_inherited_methods_before_loading_sources()
-> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    if !home.join("jre/lib/rt.jar").is_file() || !home.join("src.zip").is_file() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src/writing");
    fs::create_dir_all(&src)?;
    fs::write(
        src.join("Layout.java"),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/navigation/ordering/Layout.java"
        )),
    )?;
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for q in ["start", "sTART", "ыЕФКЕ"] {
        let names = alternatives(&engine, q).await?;
        for expected in [
            "java.util.regex.Matcher.start(String)",
            "com.sun.net.httpserver.HttpServer.start()",
            "java.lang.Thread.start()",
        ] {
            assert!(
                names.iter().any(|s| s == expected),
                "{q} missing {expected}"
            );
        }
        for inherited in [
            "sun.net.httpserver.HttpsServerImpl.start()",
            "sun.security.ssl.SSLSocketImpl.startHandshake()",
            "jdk.nashorn.internal.runtime.regexp.JdkRegExp.DefaultMatcher.start()",
        ] {
            assert!(
                !names.iter().any(|s| s == inherited),
                "{q} included {inherited}"
            );
        }
    }
    let root = calls(&engine, "ыефке", OUT, json!({"depth":0,"timeout":60000})).await?;
    assert!(root.contains("src/writing/Layout.java"), "{root}");
    Ok(())
}

#[tokio::test]
async fn modular_sdk_uses_the_declaring_thread_type_across_nested_interfaces() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    if !matches!(rivo_toolchain::jdk::major(&home), Some(21 | 25))
        || !home.join("lib/src.zip").is_file()
    {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Marker.java"), "class Marker {}")?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    let names = alternatives(&engine, "start").await?;
    for expected in [
        "java.util.regex.MatchResult.start(String)",
        "java.lang.Thread.Builder.start(Runnable)",
        "java.lang.Thread.start(ThreadContainer)",
        "java.lang.Thread.start()",
    ] {
        assert!(names.iter().any(|s| s == expected), "missing {expected}");
    }
    for inherited in [
        "java.util.regex.Matcher.start(String)",
        "java.lang.ThreadBuilders.PlatformThreadBuilder.start(Runnable)",
        "java.lang.ThreadBuilders.VirtualThreadBuilder.start(Runnable)",
        "java.lang.VirtualThread.start(ThreadContainer)",
    ] {
        assert!(
            !names.iter().any(|s| s == inherited),
            "included {inherited}"
        );
    }
    Ok(())
}
