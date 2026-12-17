//! Strict call lookup has a distinct fallback for a constructor member.
use super::{Arc, Config, Engine, OUT, Result, alternatives, calls, fs, json};

fn workspace() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Orders.java"),
        r#"package flow;
class Parcel {
    Parcel() { pick(); }
    Parcel(int n) { send(); }
    Parcel(String s) { store(); }
    void pick() {}
    void send() {}
    void store() {}
}
class ParcelFactory { void buildParcel() {} }
class Receipt { Receipt() {} }
class ReceiptService { void getReceiptCode() {} }
class SingleBox { SingleBox(String name) {} }
class SingleBoxBuilder { void buildSingleBox(String s) {} }
class PlainBox {}
class PlainBoxBuilder { void beginPlainBox() {} }
class Shipment {
    Shipment() { pack(); }
    void Shipment() { label(); }
    void Shipment(String text) { label(); }
    void pack() {}
    void label() {}
}
"#,
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    Ok((dir, e))
}

#[tokio::test]
async fn single_constructor_member_with_parentheses_includes_qualified_name_hits() -> Result<()> {
    let (_root, e) = workspace()?;
    for q in [
        "flow.Receipt.Receipt()",
        "flow.Receipt#Receipt()",
        "flow.Receipt.Receipt(String)",
    ] {
        assert_eq!(
            alternatives(&e, q).await?,
            ["flow.Receipt()", "flow.ReceiptService.getReceiptCode()"],
            "{q}"
        );
    }
    let tree = calls(&e, "flow.Receipt.Receipt", OUT, json!({"depth":0})).await?;
    assert!(tree.contains("Receipt()"), "{tree}");
    for q in [
        "flow.SingleBox.SingleBox()",
        "flow.SingleBox.SingleBox(java.lang.String)",
    ] {
        assert_eq!(
            alternatives(&e, q).await?,
            [
                "flow.SingleBox(String)",
                "flow.SingleBoxBuilder.buildSingleBox(String)"
            ],
            "{q}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn exact_overload_wins_but_invalid_parameter_syntax_retains_all_candidates() -> Result<()> {
    let (_root, e) = workspace()?;
    for (params, call) in [
        ("()", "pick()"),
        ("(int)", "send()"),
        ("(java.lang.String)", "store()"),
    ] {
        let tree = calls(
            &e,
            &format!("flow.Parcel.Parcel{params}"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        assert!(tree.contains(call), "{tree}");
    }
    for params in ["( int )", "(String)", "(boolean)"] {
        let q = format!("flow.Parcel.Parcel{params}");
        let choices = alternatives(&e, &q).await?;
        assert_eq!(choices.len(), 4, "{q}: {choices:?}");
        for name in [
            "flow.Parcel()",
            "flow.Parcel(int)",
            "flow.Parcel(String)",
            "flow.ParcelFactory.buildParcel()",
        ] {
            assert!(choices.iter().any(|s| s == name), "{q}: {choices:?}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn implicit_constructor_only_accepts_an_empty_parameter_list() -> Result<()> {
    let (_root, e) = workspace()?;
    for q in ["flow.PlainBox", "flow.PlainBox()", "flow.PlainBox.PlainBox"] {
        let tree = calls(&e, q, OUT, json!({"depth":0})).await?;
        assert!(tree.contains("PlainBox()"), "{q}: {tree}");
    }
    assert_eq!(
        alternatives(&e, "flow.PlainBox(String)").await?,
        [
            "flow.PlainBox()",
            "flow.PlainBoxBuilder()",
            "flow.PlainBoxBuilder.beginPlainBox()"
        ]
    );
    let tree = calls(&e, "flow.PlainBox.PlainBox()", OUT, json!({"depth":0})).await?;
    assert!(tree.contains("beginPlainBox()"), "{tree}");
    Ok(())
}

#[tokio::test]
async fn methods_named_like_the_type_remain_distinct_from_creation() -> Result<()> {
    let (_root, e) = workspace()?;
    assert_eq!(
        alternatives(&e, "flow.Shipment").await?,
        ["flow.Shipment()", "flow.Shipment(String)"]
    );
    let method = calls(&e, "flow.Shipment(String)", OUT, json!({"depth":1})).await?;
    assert!(method.contains("label()"), "{method}");
    let choices = alternatives(&e, "flow.Shipment.Shipment(String)").await?;
    assert_eq!(choices, ["flow.Shipment()", "flow.Shipment(String)"]);
    Ok(())
}

#[tokio::test]
async fn jdk_8_object_constructor_exposes_the_management_api_collision() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    if !home.join("jre/lib/rt.jar").is_file() {
        return Ok(());
    }
    let (_root, e) = workspace()?;
    let options = alternatives(&e, "java.lang.Object.Object()").await?;
    assert_eq!(
        options,
        [
            "java.lang.Object()",
            "java.lang.management.PlatformManagedObject.getObjectName()"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn jdk_8_implicit_sdk_constructors_and_declared_methods_have_distinct_origins() -> Result<()>
{
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    if !home.join("jre/lib/rt.jar").is_file() || !home.join("src.zip").is_file() {
        return Ok(());
    }
    let (_dir, e) = workspace()?;
    for (q, expected) in [
        (
            "java.lang.Object.Object",
            "jre/lib/rt.jar!/java/lang/Object.class",
        ),
        (
            "java.lang.Object#getClass()",
            "src.zip!/java/lang/Object.java",
        ),
        (
            "java.util.concurrent.TimeUnit.TimeUnit()",
            "jre/lib/rt.jar!/java/util/concurrent/TimeUnit.class",
        ),
        (
            "java.util.concurrent.TimeUnit.toMillis(long)",
            "src.zip!/java/util/concurrent/TimeUnit.java",
        ),
        (
            "java.util.HashMap.HashMap()",
            "src.zip!/java/util/HashMap.java",
        ),
    ] {
        let tree = calls(&e, q, OUT, json!({"depth":0})).await?;
        assert!(tree.contains(expected), "{q}: {tree}");
        if q.ends_with("TimeUnit()") {
            assert!(tree.starts_with("└─ + TimeUnit()"), "{tree}");
        }
    }
    let reason = calls(&e, "java.util.concurrent.TimeUnit", OUT, json!({"depth":0}))
        .await
        .unwrap_err()
        .to_string();
    assert!(reason.contains("No callable symbol"), "{reason}");
    Ok(())
}

#[tokio::test]
async fn enhanced_constructor_queries_do_not_use_strict_fuzzy_candidates() -> Result<()> {
    let (dir, _strict) = workspace()?;
    let enhanced = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    for q in ["flow.Receipt()", "flow.Receipt.Receipt()"] {
        let tree = calls(&enhanced, q, OUT, json!({"depth":0})).await?;
        assert!(tree.contains("Receipt()"), "{tree}");
    }
    for q in [
        "flow.Receipt(String)",
        "flow.Receipt.Receipt(String)",
        "flow.Parcel.Parcel(double)",
    ] {
        let reason = calls(&enhanced, q, OUT, json!({"depth":0}))
            .await
            .unwrap_err()
            .to_string();
        assert!(reason.contains("No callable symbol"), "{reason}");
    }
    Ok(())
}

#[tokio::test]
async fn jdk_8_call_roots_follow_declarations_including_generated_enum_members() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    if !home.join("jre/lib/rt.jar").is_file() || !home.join("src.zip").is_file() {
        return Ok(());
    }
    let (_root, e) = workspace()?;
    for (q, rel) in [
        (
            "java.nio.file.AccessMode.values()",
            "rt.jar!/java/nio/file/AccessMode.class",
        ),
        (
            "java.lang.annotation.ElementType.valueOf(String)",
            "rt.jar!/java/lang/annotation/ElementType.class",
        ),
        (
            "java.util.concurrent.RecursiveTask.RecursiveTask()",
            "rt.jar!/java/util/concurrent/RecursiveTask.class",
        ),
        (
            "java.util.concurrent.RecursiveTask.compute()",
            "src.zip!/java/util/concurrent/RecursiveTask.java",
        ),
        (
            "java.util.TimerTask.TimerTask()",
            "src.zip!/java/util/TimerTask.java",
        ),
        (
            "java.io.InputStream.InputStream",
            "rt.jar!/java/io/InputStream.class",
        ),
        (
            "java.io.InputStream.read()",
            "src.zip!/java/io/InputStream.java",
        ),
    ] {
        let tree = calls(&e, q, OUT, json!({"depth":0,"timeout":60000})).await?;
        assert!(tree.contains(rel), "{q}: {tree}");
    }
    let opts = alternatives(&e, "java.io.InputStream.InputStream()").await?;
    assert_eq!(opts.len(), 3, "{opts:?}");
    assert_eq!(opts[0], "java.io.InputStream()");
    assert!(
        opts[1..]
            .iter()
            .all(|n| n.contains("ImageInputStreamSpi.createInputStreamInstance(")),
        "{opts:?}"
    );
    Ok(())
}

#[tokio::test]
async fn method_and_constructor_abbreviations_use_distinct_parameter_spelling() -> Result<()> {
    let (_dir, e) = workspace()?;
    let mut short = alternatives(&e, "flow.Shipment(java.lang.String)").await?;
    short.sort();
    assert_eq!(short, ["flow.Shipment()", "flow.Shipment(String)"]);
    let method = calls(
        &e,
        "flow.Shipment.Shipment(java.lang.String)",
        OUT,
        json!({"depth":1}),
    )
    .await?;
    assert!(
        method.contains("label()") && !method.contains("pack()"),
        "{method}"
    );
    let ctor = calls(&e, "flow.Shipment.Shipment()", OUT, json!({"depth":1})).await?;
    assert!(
        ctor.contains("pack()") && !ctor.contains("label()"),
        "{ctor}"
    );
    let err = calls(&e, "flow.Shipment.Shipment", OUT, json!({"depth":0}))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("Shipment() of class flow.Shipment")
            && err.contains("Shipment(String text): void"),
        "{err}"
    );
    Ok(())
}

#[tokio::test]
async fn implicit_binary_constructor_candidates_keep_parameter_names_from_attached_sources()
-> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    if !home.join("jre/lib/rt.jar").is_file() || !home.join("src.zip").is_file() {
        return Ok(());
    }
    let (_root, e) = workspace()?;
    let options = calls(
        &e,
        "java.util.concurrent.ForkJoinTask.ForkJoinTask()",
        OUT,
        json!({"depth":0,"timeout":60000}),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(
        options.contains("ForkJoinTask() of class java.util.concurrent.ForkJoinTask"),
        "{options}"
    );
    assert!(
        options.contains("compareAndSetForkJoinTaskTag(short e, short tag)"),
        "{options}"
    );
    Ok(())
}

#[tokio::test]
async fn source_only_sdk_candidates_do_not_exhaust_the_project_search() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Holder.java"),
        "package ct; class Root { Root() { log(); } void log() {} }",
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    for (input, name) in [("ct.Root.Root()", "Root()"), ("ct.Root.lo", "log()")] {
        let text = calls(&engine, input, OUT, json!({"depth":0})).await?;
        assert!(text.contains(name), "{text}");
    }
    Ok(())
}

#[tokio::test]
async fn nested_type_fallback_follows_matching_methods_after_a_signature_miss() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Shipment.java"),
        r#"package cross;
class ParcelFactory {
    void buildParcel() {}
    void buildParcel(String text) {}
    static class Parcel { Parcel() {} }
}"#,
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    let choices = alternatives(&engine, "cross.ParcelFactory.Parcel(String)").await?;
    assert_eq!(choices.len(), 3);
    assert!(
        choices[..2]
            .iter()
            .all(|c| c.starts_with("cross.ParcelFactory.buildParcel(")),
        "{choices:?}"
    );
    assert_eq!(choices[2], "cross.ParcelFactory.Parcel()");
    let exact = calls(
        &engine,
        "cross.ParcelFactory.Parcel()",
        OUT,
        json!({"depth":0}),
    )
    .await?;
    assert!(exact.contains("Parcel()"), "{exact}");
    Ok(())
}
