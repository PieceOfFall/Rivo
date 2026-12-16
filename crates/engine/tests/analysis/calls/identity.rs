//! Only the strict reader collapses Java methods written like constructors.
use super::{Arc, Config, Engine, IN, OUT, Result, calls, fs, json};

fn fixture(enhanced: bool) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Report.java"),
        r#"package audit;
class Report {
    Report() { make(); }
    Report(int n) { make(); }
    void Report() { open(); }
    void Report(String id) { load(); }
    void make() {}
    void open() {}
    void load() {}
}
class Review {
    Report create() { return new Report(); }
    void view(Report r) { r.Report(); }
    void first() { Report r = new Report(); r.Report(); r.Report("x"); }
    void reverse(Report r) { r.Report(); new Report(); }
    void repeat(Report r) { r.Report(); r.Report(); new Report(); }
}
class Note { void Note() { read(); } void read() {} }
class Notes { void view() { Note n = new Note(); n.Note(); } }
"#,
    )?;
    let engine = Engine::new(
        &[dir.path().into()],
        Config {
            enhanced,
            ..Default::default()
        },
    )?;
    Ok((dir, engine))
}

#[tokio::test]
async fn strict_constructor_edges_follow_the_first_source_site_before_pagination() -> Result<()> {
    let (_dir, e) = fixture(false)?;
    for (name, expected, missing, count) in [
        ("first", "make()", "open()", 2),
        ("reverse", "open()", "make()", 2),
        ("repeat", "open()", "make()", 3),
    ] {
        let q = format!("audit.Review.{name}");
        let tree = calls(&e, &q, OUT, json!({"depth":2})).await?;
        assert!(
            tree.contains(&format!("Report() [{count} usages,"))
                && tree.contains(expected)
                && !tree.contains(missing),
            "{tree}"
        );
        assert!(!tree.contains("audit.Report.Report("), "{tree}");
        let part = calls(
            &e,
            &q,
            OUT,
            json!({"depth":1,"treePath":["audit.Report()"]}),
        )
        .await?;
        assert!(part.contains(expected) && !part.contains(missing), "{part}");
    }
    let page = calls(
        &e,
        "audit.Review.first",
        OUT,
        json!({"depth":1,"maxChildren":1,"childOffset":1}),
    )
    .await?;
    assert!(
        page.contains("audit.Report(String)") && !page.contains("audit.Report()"),
        "{page}"
    );
    let part = calls(
        &e,
        "audit.Review.first",
        OUT,
        json!({"depth":1,"treePath":["audit.Report(String)"]}),
    )
    .await?;
    assert!(part.contains("load()"), "{part}");
    Ok(())
}

#[tokio::test]
async fn strict_incoming_constructor_counts_are_distinct_from_the_named_method() -> Result<()> {
    let (_dir, e) = fixture(false)?;
    let both = calls(&e, "audit.Report.Report()", IN, json!({"depth":1})).await?;
    for part in [
        "create()",
        "view(Report)",
        "first() [2 usages,",
        "reverse(Report) [2 usages,",
        "repeat(Report) [3 usages,",
    ] {
        assert!(both.contains(part), "{both}");
    }
    let method = calls(&e, "audit.Report()", IN, json!({"depth":1})).await?;
    assert!(
        !method.contains("create()") && method.contains("repeat(Report) [2 usages,"),
        "{method}"
    );
    let implied = calls(&e, "audit.Note", IN, json!({"depth":1})).await?;
    assert!(implied.contains("view() [2 usages,"), "{implied}");
    let declared = calls(&e, "audit.Note.Note()", OUT, json!({"depth":1})).await?;
    assert!(declared.contains("read()"), "{declared}");
    Ok(())
}

#[tokio::test]
async fn enhanced_paths_keep_methods_separate_from_construction() -> Result<()> {
    let (_dir, e) = fixture(true)?;
    let tree = calls(&e, "audit.Review.first", OUT, json!({"depth":2})).await?;
    for part in [
        "audit.Report()",
        "audit.Report.Report()",
        "audit.Report.Report(String)",
        "make()",
        "open()",
        "load()",
    ] {
        assert!(tree.contains(part), "{part} in {tree}");
    }
    assert!(!tree.contains("2 usages"), "{tree}");
    for (path, yes, no) in [
        ("audit.Report()", "make()", "open()"),
        ("audit.Report.Report()", "open()", "make()"),
    ] {
        let child = calls(
            &e,
            "audit.Review.first",
            OUT,
            json!({"depth":1,"treePath":[path]}),
        )
        .await?;
        assert!(child.contains(yes) && !child.contains(no), "{child}");
    }
    Ok(())
}

#[tokio::test]
async fn long_signatures_are_shortened_only_in_idea_trees_and_choices() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Many.java"),
        r#"package arity;
class Many {
    void seven(int a, int b, int c, int d, int e, int f, int g) {}
    void eight(java.util.Map<String, Integer> a, int b, int c, int d, int e, int f, int g, int h) {}
    void send(int a, int b, int c, int d, int e, int f, int g, long h) { publish(); }
    void send(int a, int b, int c, int d, int e, int f, int g, String h) { store(); }
    void run() { send(1,2,3,4,5,6,7,8L); send(1,2,3,4,5,6,7,"hi"); }
    void publish() {}
    void store() {}
}"#,
    )?;
    let strict = Engine::new(&[dir.path().into()], Config::default())?;
    let short = "arity.Many.send(int, int, int, int, int, int, int, ...)";
    let tree = calls(&strict, "arity.Many.run", OUT, json!({"depth":1})).await?;
    assert!(
        tree.contains(short) && tree.contains("[2 usages,") && tree.lines().count() == 2,
        "{tree}"
    );
    let next = calls(
        &strict,
        "arity.Many.run",
        OUT,
        json!({"depth":1,"treePath":[short]}),
    )
    .await?;
    assert!(
        next.contains("publish()") && !next.contains("store()"),
        "{next}"
    );
    for (name, signature) in [
        (
            "arity.Many.seven",
            "seven(int, int, int, int, int, int, int)",
        ),
        (
            "arity.Many.eight",
            "eight(Map<String, Integer>, int, int, int, int, int, int, ...)",
        ),
    ] {
        let view = calls(&strict, name, OUT, json!({"depth":0})).await?;
        assert!(view.contains(signature), "{view}");
    }
    let err = calls(&strict, "arity.Many.send", IN, json!({"depth":0}))
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(err.matches(short).count(), 2, "{err}");
    assert!(err.contains("int f, int g, ...): void"), "{err}");
    let enhanced = Engine::new(
        &[dir.path().into()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let tree = calls(&enhanced, "arity.Many.run", OUT, json!({"depth":1})).await?;
    assert!(
        tree.contains("int, long)") && tree.contains("int, String)") && !tree.contains("..."),
        "{tree}"
    );
    Ok(())
}

#[tokio::test]
async fn unnamed_package_constructors_repeat_only_the_top_level_name_in_strict_paths() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Ticket.java"),
        r#"class Ticket {
    Ticket(String id) { save(); }
    void save() {}
    static class Label { Label(Ticket t) { t.save(); } }
}
class Desk {
    void issue() { Ticket t = new Ticket("x"); new Ticket.Label(t); }
}"#,
    )?;
    for enhanced in [false, true] {
        let engine = Engine::new(
            &[dir.path().into()],
            Config {
                enhanced,
                ..Default::default()
            },
        )?;
        let top = if enhanced {
            "Ticket(String)"
        } else {
            "Ticket.Ticket(String)"
        };
        for (name, direction) in [("Ticket.save", IN), ("Desk.issue", OUT)] {
            let tree = calls(&engine, name, direction, json!({"depth":1})).await?;
            assert!(
                tree.contains(&format!("treePath=[\"{top}\"]"))
                    && tree.contains("treePath=[\"Ticket.Label(Ticket)\"]"),
                "{tree}"
            );
        }
        let next = calls(
            &engine,
            "Desk.issue",
            OUT,
            json!({"depth":1,"treePath":[top]}),
        )
        .await?;
        assert!(next.contains("save()"), "{next}");
    }
    Ok(())
}
