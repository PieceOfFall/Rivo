use anyhow::Result;
use rivo_core::{Budget, Project, Search};
use rivo_java::Index;
use serde_json::json;
use std::fs;

#[test]
fn incremental_index_tracks_changes_even_with_same_length_and_keeps_readers_consistent()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::open(dir.path())?;
    fs::write(
        dir.path().join("Thing.java"),
        "package p; class Thing { int one(){return 1;} }",
    )?;
    fs::write(dir.path().join("Extra.kt"), "package p\nclass Extra\n")?;
    let budget = Budget::seconds(10);
    let db = Index::new(p.clone());
    let first = db.refresh(&budget)?;
    assert_eq!(first.stats.parsed, 2);
    assert_eq!(first.stats.files, 2);
    assert_eq!(first.named("one").len(), 1);
    assert_eq!(first.named("Extra").len(), 1);
    let query: Search = serde_json::from_value(json!({"q":"Thing.on","paths":["*.java"]}))?;
    assert_eq!(
        first.search(&query, &budget)?["items"][0]["filePath"],
        "Thing.java"
    );
    fs::write(
        dir.path().join("Thing.java"),
        "package p; class Thing { int two(){return 2;} }",
    )?;
    db.invalidate("Thing.java");
    let next = db.snapshot(&budget)?;
    assert_eq!(first.named("one").len(), 1);
    assert_eq!(next.stats.parsed, 1);
    assert_eq!(next.named("two").len(), 1);
    assert!(next.named("one").is_empty());
    drop(db);
    let db2 = Index::new(p);
    let warm = db2.refresh(&budget)?;
    assert_eq!(warm.stats.loaded, 2);
    assert_eq!(warm.stats.parsed, 0);
    assert_eq!(warm.named("two").len(), 1);
    fs::remove_file(dir.path().join("Thing.java"))?;
    db2.invalidate("Thing.java");
    let deleted = db2.snapshot(&budget)?;
    assert_eq!(deleted.stats.files, 1);
    assert!(deleted.named("two").is_empty());
    assert_eq!(warm.named("two").len(), 1);
    Ok(())
}

#[test]
fn watcher_detects_external_edits_without_client_invalidation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Old.java");
    fs::write(&path, "class Old {}")?;
    let db = Index::new(Project::open(dir.path())?);
    let budget = Budget::seconds(7);
    assert_eq!(db.snapshot(&budget)?.named("Old").len(), 1);
    fs::write(path, "class New {}")?;
    loop {
        if db.snapshot(&budget)?.named("New").len() == 1 {
            break;
        }
        budget.check()?;
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Ok(())
}

#[test]
fn ignored_files_do_not_leak_into_symbol_results_and_cancelled_refresh_is_safe() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir(dir.path().join("target"))?;
    fs::write(dir.path().join("target/Fake.java"), "class Fake {}")?;
    fs::write(dir.path().join("Real.java"), "class Real {}")?;
    let db = Index::new(Project::open(dir.path())?);
    let budget = Budget::seconds(10);
    let good = db.snapshot(&budget)?;
    assert_eq!(good.stats.files, 1);
    assert_eq!(good.named("Fake").len(), 0);
    assert!(db.refresh(&Budget::seconds(0)).is_err());
    assert_eq!(db.snapshot(&budget)?.named("Real").len(), 1);
    Ok(())
}

#[test]
fn sparse_refresh_preserves_cross_file_positions_and_old_readers_without_rebuilding_all_tables()
-> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let budget = Budget::seconds(10);
    for name in ["A", "B", "C", "D"] {
        fs::write(
            root.join(format!("{name}.java")),
            format!(
                "package demo; class {name} {{int price(){{return 1;}} int x(){{return price();}}}}"
            ),
        )?;
    }
    let index = Index::new(Project::open(root)?);
    let first = index.refresh(&budget)?;
    assert_eq!(first.named("price").len(), 4);
    assert_eq!(first.references_named("price").len(), 4);
    // Warm lookups must never populate an obsolete revision.
    let calls =
        rivo_java::Resolver::new(&first).usages(first.lookup("B.price")?.into(), &budget)?;
    assert_eq!(calls.references.len(), 1);
    for key in ["B", "D"] {
        fs::write(
            root.join(format!("{key}.java")),
            format!(
                "package shop; class New{key} {{int extra; int net(){{return 4;}} int next(){{return net()+net();}}}}"
            ),
        )?;
        index.invalidate(format!("{key}.java"));
    }
    let next = index.snapshot(&budget)?;
    let stats = serde_json::to_value(&next.stats)?;
    assert_eq!(stats["incremental"], true, "{stats}");
    assert_eq!(stats["changedFiles"], 2);
    assert_eq!(
        next.named("price")
            .iter()
            .map(|id| next.path(id.file))
            .collect::<Vec<_>>(),
        ["A.java", "C.java"]
    );
    assert_eq!(next.types_named("shop.NewB").len(), 1);
    assert!(next.types_named("demo.B").is_empty());
    assert_eq!(next.references_named("net").len(), 4);
    assert!(next.references_named("net").windows(2).all(|w| w[0] < w[1]));
    let calls =
        rivo_java::Resolver::new(&next).usages(next.lookup("shop.NewB.net")?.into(), &budget)?;
    assert_eq!(calls.references.len(), 2);
    assert_eq!(first.references_named("price").len(), 4);
    assert!(first.types_named("shop.NewB").is_empty());
    let search: Search = serde_json::from_value(json!({"q":"price"}))?;
    assert_eq!(
        next.search(&search, &budget)?["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let overlay = next.overlay(
        [(
            next.file("C.java")?,
            "package demo; class C { int net(){return 1;} }",
        )],
        &budget,
    )?;
    assert_eq!(overlay.named("price").len(), 1);
    assert_eq!(overlay.named("net").len(), 3);
    assert_eq!(next.named("price").len(), 2);
    fs::write(root.join("E.java"), "package demo; class E {}")?;
    index.invalidate("E.java");
    let added = index.snapshot(&budget)?;
    assert_eq!(added.stats.files, 5);
    assert_eq!(serde_json::to_value(&added.stats)?["incremental"], false);
    Ok(())
}

#[test]
fn shared_reference_bindings_are_versioned_even_when_only_the_receiver_hierarchy_changes()
-> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fs::write(
        root.join("Types.java"),
        "package p; class Base { int run(){return 0;} } class Other { int run(){return 1;} } class Target extends Base {}",
    )?;
    let mut caller =
        String::from("package p; class Caller { int sum(Target t) { int result = 0;\n");
    for _ in 0..100 {
        caller.push_str("result += t.run();\n");
    }
    caller.push_str("return result; } }");
    fs::write(root.join("Caller.java"), caller)?;
    let db = Index::new(Project::open(root)?);
    let budget = Budget::seconds(10);
    let original = db.snapshot(&budget)?;
    let count = |db: &rivo_java::Snapshot, query: &str| -> Result<usize> {
        Ok(rivo_java::Resolver::new(db)
            .usages(db.lookup(query)?.into(), &budget)?
            .references
            .len())
    };
    assert_eq!(count(&original, "p.Base.run()")?, 100);
    assert_eq!(count(&original, "p.Other.run()")?, 0);
    assert_eq!(original.cached_reference_count(), 100);
    fs::write(
        root.join("Types.java"),
        "package p; class Base { int run(){return 0;} } class Other { int run(){return 1;} } class Target extends Other {}",
    )?;
    db.invalidate("Types.java");
    let changed = db.snapshot(&budget)?;
    assert_eq!(changed.cached_reference_count(), 0);
    assert_eq!(count(&changed, "p.Base.run()")?, 0);
    assert_eq!(count(&changed, "p.Other.run()")?, 100);
    assert_eq!(count(&original, "p.Base.run()")?, 100);
    assert_eq!(changed.cached_reference_count(), 100);
    Ok(())
}

#[test]
fn incremental_names_match_fresh_tables_over_repeated_mixed_source_edits() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let budget = Budget::seconds(20);
    let index = Index::new(Project::open(root)?);
    fs::write(
        root.join("Base.java"),
        "package p; class Base { int x(){return 1;} }",
    )?;
    fs::write(
        root.join("Child.kt"),
        "package p\nclass Child : Base() { fun call() = x() }\n",
    )?;
    let mut current = index.snapshot(&budget)?;
    for n in 0..24 {
        let file = if n % 2 == 0 { "Base.java" } else { "Child.kt" };
        let text = match n % 6 {
            0 => "package p; class Price { int y(int n){return n;} int f(){return y(9);} }",
            1 => "package p\nclass NewName { fun call() = Price().y(1) }",
            2 => "package p; class Price { int y(int n {return n;} }",
            3 => "package p\nclass NewName { fun x() = 7 }",
            4 => "package p; class Base { int x(){return 1;} }",
            _ => "package p\nclass Child : Base() { fun call() = x() }\n",
        };
        current = current
            .overlay([(current.file(file)?, text)], &budget)?
            .into();
        let fresh = rivo_java::Snapshot::for_navigation(current.files.clone(), &budget)?;
        for name in ["Base", "Price", "x", "y", "f", "Child", "NewName", "call"] {
            assert_eq!(current.named(name), fresh.named(name));
            assert_eq!(
                current.types_named(&format!("p.{name}")),
                fresh.types_named(&format!("p.{name}"))
            );
            assert_eq!(current.references_named(name), fresh.references_named(name));
        }
        assert_eq!(current.stats.source_bytes, fresh.stats.source_bytes);
        assert_eq!(current.stats.syntax_errors, fresh.stats.syntax_errors);
        assert_eq!(current.stats.symbols, fresh.stats.symbols);
        assert_eq!(current.stats.references, fresh.stats.references);
    }
    Ok(())
}

#[test]
fn name_search_keeps_wildcards_unicode_and_snapshots_after_an_equal_length_edit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Store.java");
    let v1 = "class Store { int getByteBuffer2(){return 0;} int getKind(){return 1;} }";
    let v2 = v1.replace("getByteBuffer2", "getLongLoader3");
    assert_eq!(v1.len(), v2.len());
    fs::write(&path, v1)?;
    fs::write(dir.path().join("Catalog.kt"), "class 数据库服务\n")?;
    let index = Index::new(Project::open(dir.path())?);
    let budget = Budget::seconds(10);
    let first = index.refresh(&budget)?;
    fs::write(&path, &v2)?;
    index.invalidate("Store.java");
    let next = index.snapshot(&budget)?;
    assert!(next.stats.incremental);
    fs::write(&path, v1)?;
    index.invalidate("Store.java");
    let restored = index.snapshot(&budget)?;
    for (view, original) in [(&first, true), (&next, false), (&restored, true)] {
        for (text, present) in [
            ("Store.gBB2", original),
            ("get Byte Buff", original),
            ("Store*ByteBuffer2", original),
            ("gLL3", !original),
            ("getLongLoader3", !original),
            ("Store*getKind", true),
            ("数服", true),
        ] {
            let query: Search = serde_json::from_value(json!({"q":text}))?;
            let found = view.search(&query, &budget)?;
            assert_eq!(
                found["items"].as_array().unwrap().len(),
                usize::from(present),
                "{text} on original={original}: {found}"
            );
        }
    }
    Ok(())
}

#[test]
fn cold_and_restored_snapshots_preserve_every_serialized_source_fact() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let budget = Budget::seconds(10);
    let project = Project::open(dir.path())?;
    let cases = [
        (
            "Batch.java",
            rivo_syntax::Lang::Java,
            r#"package p;
class Batch {
    String 标题(String s, long n, Boolean f) { return s + n + f; }
    String go(String[] names) {
        String a = 标题(names[0], 5L, true);
        return 标题(a, 8L, null) + 标题("ok", 1L, false);
    }
}"#,
        ),
        (
            "页面.kt",
            rivo_syntax::Lang::Kotlin,
            r#"package p
class 页面 {
    fun 执行(b: Batch): String = b.标题("你好", 2L, true) + b.标题("测试", 3L, false)
}
"#,
        ),
    ];
    for (path, _, text) in cases {
        fs::write(dir.path().join(path), text)?;
    }
    let first = Index::new(project.clone()).refresh(&budget)?;
    let second = Index::new(project).refresh(&budget)?;
    assert_eq!(first.stats.parsed, cases.len());
    assert_eq!(second.stats.loaded, cases.len());
    for (path, lang, text) in cases {
        let mut original = rivo_syntax::parse_project(lang, text, &budget)?;
        assert!(original.diagnostics.is_empty());
        assert_eq!(
            !original.java_fragments.is_empty(),
            lang == rivo_syntax::Lang::Java
        );
        let encoded = postcard::to_allocvec(&original)?;
        // Only project snapshots carry inspection fragments. Verify the
        // complete source view independently of that additional payload.
        original.java_fragments = Box::default();
        let plain = rivo_syntax::parse(lang, text, &budget)?;
        assert_eq!(
            postcard::to_allocvec(&original)?,
            postcard::to_allocvec(&plain)?
        );
        for snapshot in [&first, &second] {
            let unit = snapshot.unit(snapshot.file(path)?);
            assert_eq!(postcard::to_allocvec(unit)?, encoded);
            assert_eq!(snapshot.references_named("标题").len(), 5);
        }
    }
    Ok(())
}

#[test]
fn cross_file_queries_observe_completed_writes_and_directory_moves_without_a_polling_gap()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(root.join("A.java"), "class A { B value; }")?;
    fs::create_dir(root.join("api"))?;
    fs::write(root.join("api/B.java"), "class B { int start; }")?;
    let index = Index::new(Project::open(root)?);
    let budget = Budget::seconds(20);
    let original = index.snapshot_for(["A.java"], &budget)?;
    let lib = root.join("api/B.java");
    for i in 0..32 {
        let name = format!("field{i:02}");
        let text = format!("class B {{ int {name}; }}");
        if i % 2 == 0 {
            fs::write(&lib, text)?;
        } else {
            fs::write(root.join("api/swap"), text)?;
            fs::rename(root.join("api/swap"), &lib)?;
        }
        let db = index.snapshot_for(["A.java"], &budget)?;
        assert_eq!(db.named(&name).len(), 1, "revision {i} was stale");
        assert_eq!(db.stats.reused, 1);
    }
    assert_eq!(original.named("start").len(), 1);
    fs::rename(root.join("api"), root.join("model"))?;
    let moved = index.snapshot_for(["A.java"], &budget)?;
    assert!(moved.file("model/B.java").is_ok());
    assert!(moved.file("api/B.java").is_err());
    fs::write(root.join("model/B.java"), "class B { int moved; }")?;
    assert_eq!(
        index
            .snapshot_for(["A.java"], &budget)?
            .named("moved")
            .len(),
        1
    );
    fs::create_dir_all(root.join("new/deep"))?;
    fs::write(root.join("new/deep/C.kt"), "class Added\n")?;
    assert_eq!(index.snapshot(&budget)?.named("Added").len(), 1);
    fs::write(root.join(".gitignore"), "new/\n")?;
    assert!(index.snapshot(&budget)?.named("Added").is_empty());
    fs::write(root.join(".gitignore"), "")?;
    fs::write(root.join("new/deep/C.kt"), "class Restored\n")?;
    assert_eq!(index.snapshot(&budget)?.named("Restored").len(), 1);
    fs::write(root.join("new/deep/C.kt"), "class Rewritten\n")?;
    assert_eq!(index.snapshot(&budget)?.named("Rewritten").len(), 1);
    Ok(())
}

#[test]
fn file_words_are_generation_scoped_and_cancellable() -> Result<()> {
    use std::{sync::Arc, time::Duration};

    let dir = tempfile::tempdir()?;
    let project = Project::open(dir.path())?;
    fs::write(
        dir.path().join("User.java"),
        "class User { /* token token */ }",
    )?;
    fs::write(dir.path().join("names.txt"), "token\n")?;
    fs::write(dir.path().join("binary.dat"), b"\0token")?;
    fs::create_dir(dir.path().join("target"))?;
    fs::write(dir.path().join("target/ignored.txt"), "token")?;
    let index = Index::new(project);
    let budget = Budget::seconds(10);
    let lengths = |words: &rivo_java::WordIndex| -> Result<Vec<u64>> {
        let mut lengths = vec![];
        words.process_files(
            "token",
            |_| true,
            |len| {
                lengths.push(len);
                false
            },
            &budget,
        )?;
        Ok(lengths)
    };
    let first = index.word_index(&budget)?;
    assert!(Arc::ptr_eq(&first, &index.word_index(&budget)?));
    let before = lengths(&first)?;
    assert_eq!(before.len(), 2);
    assert!(first.process_files("token", |p| p.ends_with(".txt"), |n| n == 6, &budget)?);
    fs::write(dir.path().join("names.txt"), "other\n")?;
    index.invalidate("names.txt");
    let cancelled = Budget::seconds(10);
    cancelled.cancel.cancel();
    assert!(index.word_index(&cancelled).is_err());
    assert!(
        first
            .process_files("token", |_| true, |_| true, &cancelled)
            .is_err()
    );
    let next = index.word_index(&budget)?;
    assert!(!Arc::ptr_eq(&first, &next));
    assert_eq!(lengths(&first)?, before);
    assert_eq!(lengths(&next)?.len(), 1);
    assert!(index.release_if_idle(Duration::ZERO));
    assert!(!Arc::ptr_eq(&next, &index.word_index(&budget)?));
    Ok(())
}

#[test]
fn final_literal_candidates_follow_reference_only_edits_and_cancellation() -> Result<()> {
    use rivo_java::{Resolver, Snapshot};

    let dir = tempfile::tempdir()?;
    let defs = "package p; public interface Flags { int MASK = 0xffffffff; }";
    let before = "package p; class Read { long f(int value) { return value; } }";
    let after = "package p; class Read { long f(int MASK) { return Flags.MASK; } }";
    fs::write(dir.path().join("Flags.java"), defs)?;
    fs::write(dir.path().join("Read.java"), before)?;
    let budget = Budget::seconds(10);
    let index = Index::new(Project::open(dir.path())?);
    let first = index.snapshot(&budget)?;
    let file = first.file("Read.java")?;
    let check = |db: &Snapshot, count: usize| -> Result<()> {
        let mut resolver = Resolver::new(db);
        let cancelled = Budget::seconds(10);
        cancelled.cancel.cancel();
        assert!(resolver.negative_hex_references(file, &cancelled).is_err());
        let sites = resolver.negative_hex_references(file, &budget)?;
        assert_eq!(sites.len(), count);
        for &site in &sites {
            assert_eq!(site.file, file);
            assert_eq!(db.reference(site).name.as_str(), "MASK");
        }
        assert!(resolver.negative_hex_references(file, &cancelled).is_err());
        assert_eq!(resolver.negative_hex_references(file, &budget)?, sites);
        Ok(())
    };

    // Only the consumer changes. The first snapshot has no postings for MASK.
    check(&first, 0)?;
    let second = first.overlay([(file, after)], &budget)?;
    check(&second, 1)?;
    let shadowed = after.replace("Flags.MASK", "MASK");
    let third = second.overlay([(file, shadowed.as_str())], &budget)?;
    check(&third, 0)?;
    check(&second, 1)?;
    check(&first, 0)?;
    Ok(())
}

#[test]
fn source_packages_follow_overlay_replacements_without_changing_the_old_snapshot() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Data.java"),
        "package example.nested.tools; class Data {}",
    )?;
    fs::write(
        dir.path().join("Other.java"),
        "package example.nested$other; class Other {}",
    )?;
    let budget = Budget::seconds(15);
    let original = Index::new(Project::open(dir.path())?).refresh(&budget)?;
    let first = rivo_java::Resolver::new(&original);
    for name in [
        "example",
        "example.nested",
        "example.nested.tools",
        "example.nested$other",
    ] {
        assert!(first.has_source_package(name, &budget)?, "{name}");
    }
    assert!(!first.has_source_package("example.nest", &budget)?);
    assert!(!first.has_source_package("example.nested.tools.Data", &budget)?);
    let file = original.file("Data.java")?;
    let changed = original.overlay([(file, "package moved; class Data {}")], &budget)?;
    let next = rivo_java::Resolver::new(&changed);
    assert!(next.has_source_package("moved", &budget)?);
    assert!(!next.has_source_package("example.nested", &budget)?);
    assert!(next.has_source_package("example.nested$other", &budget)?);
    assert!(first.has_source_package("example.nested", &budget)?);
    assert!(!first.has_source_package("moved", &budget)?);
    Ok(())
}
