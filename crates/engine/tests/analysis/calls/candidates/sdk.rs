//! Runtime class files and attached sources must agree on declaration identity.
use super::{Config, Engine, OUT, Result, alternatives, calls, fs, json, project};
use rivo_toolchain::jdk::java_home;

#[tokio::test]
async fn nested_sdk_candidates_follow_attached_source_owners() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    if !home.join("src.zip").is_file() && !home.join("lib/src.zip").is_file() {
        return Ok(());
    }
    let (_dir, e) = project()?;
    let names = alternatives(&e, "java.util.Map.Entry.getKey()").await?;
    for ty in [
        "Map.Entry",
        "TreeMap.Entry",
        "WeakHashMap.Entry",
        "EnumMap.EntryIterator.Entry",
        "IdentityHashMap.EntryIterator.Entry",
    ] {
        assert!(
            names.contains(&format!("java.util.{ty}.getKey()")),
            "{names:?}"
        );
    }
    let more = alternatives(&e, "java.util.List.add").await?;
    assert!(
        more.contains(&"java.awt.List.add(String, int)".to_owned()),
        "{more:?}"
    );
    if !home.join("jre/lib/rt.jar").is_file() {
        return Ok(());
    }
    let roots = alternatives(&e, "ct.Root").await?;
    assert!(
        roots.contains(&"java.lang.reflect.Constructor.getRoot()".to_owned()),
        "{roots:?}"
    );
    assert!(
        roots.iter().all(|name| !name.contains("dispatch.")),
        "{roots:?}"
    );
    assert_eq!(roots.len(), 6, "{roots:?}");
    let items = alternatives(&e, "java.util.List.add(int,E)").await?;
    assert!(
        !items.iter().any(|s| s.contains(".listIterator.add(")),
        "{items:?}"
    );
    assert_eq!(items.len(), 63, "{items:?}");
    assert_eq!(
        items
            .iter()
            .filter(|s| s.starts_with("java.util.SubList.addAll("))
            .count(),
        2
    );
    let results = e
        .call(
            "search_symbol",
            json!({"q":"java.util.Map.Entry.getKey"}),
            Default::default(),
        )
        .await?;
    assert_eq!(results, json!({"items":[]}));
    Ok(())
}

#[tokio::test]
async fn jdk8_extension_members_and_short_owner_overrides_use_runtime_archives() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    if !home.join("jre/lib/ext/nashorn.jar").is_file() || !home.join("src.zip").is_file() {
        return Ok(());
    }
    let (_dir, e) = project()?;
    let target = "jdk.nashorn.internal.codegen.CompileUnit.getCode()";
    let tree = calls(&e, target, OUT, json!({"depth":0})).await?;
    assert!(
        tree.contains("nashorn.jar!/jdk/nashorn/internal/codegen/CompileUnit.class"),
        "{tree}"
    );
    let names = alternatives(&e, "getCode()").await?;
    assert!(names.iter().any(|n| n == target), "{names:?}");
    assert!(
        !names.contains(&"sun.applet.AppletViewerPanel.getCode()".into()),
        "{names:?}"
    );
    assert_eq!(
        alternatives(&e, "java.util.List.add").await?,
        [
            "java.util.List.add(E)",
            "java.util.List.add(int, E)",
            "java.awt.List.add(String)",
            "java.awt.List.add(String, int)"
        ]
    );
    assert_eq!(
        alternatives(&e, "java.awt.List.add").await?,
        [
            "java.awt.List.add(String)",
            "java.awt.List.add(String, int)",
            "java.util.List.add(int, E)"
        ]
    );
    for method in ["size()", "get(int)"] {
        let tree = calls(
            &e,
            &format!("java.util.List.{method}"),
            OUT,
            json!({"depth":0}),
        )
        .await?;
        assert!(tree.contains("java/util/List.java"), "{tree}");
    }
    Ok(())
}

#[tokio::test]
async fn class_search_limits_apply_to_the_short_pattern_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = dir.path();
    for package in ["east", "west"] {
        fs::create_dir(base.join(package))?;
        fs::write(
            base.join(package).join("Label.java"),
            format!(
                r#"package {package};
public class Label {{
    public int text() {{ return 1; }}
    public int weight() {{ return 2; }}
    public long get(long n) {{return n;}}
    public long parse(long n) {{return n;}}
}}"#
            ),
        )?;
    }
    let e = Engine::new(&[base.to_owned()], Config::default())?;
    for (name, member) in [
        ("Label.text", "text"),
        ("Label#text()", "text"),
        ("east.Label.weight", "weight"),
    ] {
        assert_eq!(
            alternatives(&e, name).await?,
            [
                format!("east.Label.{member}()"),
                format!("west.Label.{member}()")
            ]
        );
    }
    let Some(home) = java_home() else {
        return Ok(());
    };
    if !home.join("jre/lib/rt.jar").is_file() || !home.join("jre/lib/ext/nashorn.jar").is_file() {
        return Ok(());
    }
    for package in ["east", "west"] {
        let name = format!("{package}.Label.text()");
        let tree = calls(&e, &name, OUT, json!({"depth":0})).await?;
        assert!(tree.contains(&format!("{package}/Label.java")), "{tree}");
    }
    for method in ["get(long)", "parse(long)"] {
        let query = format!("east.Label.{method}");
        assert_eq!(
            alternatives(&e, &query).await?,
            [query, format!("west.Label.{method}")]
        );
    }
    for name in ["other.Label.text()", "loC"] {
        let error = calls(&e, name, OUT, json!({"depth":0})).await.unwrap_err();
        assert!(
            error.to_string().starts_with("No callable symbol found"),
            "{name}: {error}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn jdk8_override_detection_reconciles_attached_types_and_binary_descriptors() -> Result<()> {
    let Some(home) = java_home() else {
        return Ok(());
    };
    if !home.join("src.zip").is_file() || !home.join("jre/lib/rt.jar").is_file() {
        return Ok(());
    }
    let (_dir, e) = project()?;
    let names = alternatives(&e, "accept").await?;
    for expected in [
        "sun.security.util.Cache.accept(CacheVisitor<K, V>)",
        "java.awt.ContainerOrderFocusTraversalPolicy.accept(Component)",
        "com.sun.org.apache.bcel.internal.generic.Instruction.accept(Visitor)",
        "jdk.internal.org.objectweb.asm.ClassReader.accept(ClassVisitor, Attribute[], int)",
    ] {
        assert_eq!(
            names.iter().filter(|s| *s == expected).count(),
            1,
            "{expected}"
        );
    }
    let duplicate = names
        .iter()
        .filter(|s| {
            [
                "sun.security.util.MemoryCache.",
                "sun.security.util.NullCache.",
                "javax.swing.SwingContainerOrderFocusTraversalPolicy.",
                "javax.swing.SwingDefaultFocusTraversalPolicy.",
                "jdk.nashorn.internal.ir.debug.NashornClassReader.",
                "com.sun.org.apache.xalan.internal.xsltc.compiler.util.MarkerInstruction.",
            ]
            .iter()
            .any(|owner| s.starts_with(owner))
        })
        .collect::<Vec<_>>();
    assert!(duplicate.is_empty(), "{duplicate:?}");
    Ok(())
}
