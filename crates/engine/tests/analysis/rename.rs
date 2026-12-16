use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

fn sample(files: &[(&str, &str)]) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    for &(path, src) in files {
        let file = root.path().join(path);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, src)?;
    }
    let e = Engine::new(
        &[root.path().to_owned()],
        Config {
            enhanced: true,
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    Ok((root, e))
}

async fn rename(e: &Arc<Engine>, args: Value) -> Result<Value> {
    e.call("rename_refactoring", args, Default::default()).await
}

#[tokio::test]
async fn preview_overload_choice_and_apply_are_consistent() -> Result<()> {
    let java = "class A {\n void old(int i) {}\n void old(String s) {}\n void run() { old(1); old(\"old\"); } // old\n}\n";
    let (dir, e) = sample(&[
        ("A.java", java),
        (
            "B.java",
            "class B { void other(A a) { a.old(0); a.old(\"x\"); } }",
        ),
    ])?;
    let mut req =
        json!({"pathInProject":"A.java","symbolName":"old","newName":"log","preview":true});
    let ambiguous = rename(&e, req.clone()).await?;
    assert_eq!(ambiguous["error"]["kind"], "ambiguous_symbol");
    assert_eq!(ambiguous["candidates"][1]["targetIndex"], 2);
    req["targetIndex"] = json!(1);
    let result = rename(&e, req.clone()).await?;
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["affects"], json!({"files":2,"usages":2}));
    assert_eq!(result["applied"], false);
    assert_eq!(fs::read_to_string(dir.path().join("A.java"))?, java);
    req["preview"] = json!(false);
    assert_eq!(rename(&e, req).await?["applied"], true);
    let src = fs::read_to_string(dir.path().join("A.java"))?;
    assert!(src.contains("void log(int i)"));
    assert!(src.contains("log(1); old(\"old\"); } // old"));
    assert!(fs::read_to_string(dir.path().join("B.java"))?.contains("a.log(0); a.old(\"x\");"));
    let usages = e
        .call(
            "find_usages",
            json!({"symbolFqn":"A.log(int)"}),
            Default::default(),
        )
        .await?;
    assert_eq!(usages["total"], 2);
    Ok(())
}

#[tokio::test]
async fn edits_cover_interfaces_overrides_and_only_the_correct_mapper_xml() -> Result<()> {
    let api = "package a; public interface Users { String load(int id); }";
    let impls = "package a; class UsersImpl implements Users { public String load(int id){ return null; } }";
    let use_site = "package a; class Use { void load(){} void run(Users api, UsersImpl local){ api.load(2);local.load(0);load(); } }";
    let xml = "<mapper namespace='a.Users'>\r\n  <select id=\"load\">select 'load'</select>\r\n</mapper>\r\n";
    let other = "<mapper namespace='b.Users'><select id=\"load\"/></mapper>";
    let (dir, e) = sample(&[
        ("a/Users.java", api),
        ("a/UsersImpl.java", impls),
        ("a/Use.java", use_site),
        ("resources/db.xml", xml),
        ("resources/other.xml", other),
    ])?;
    let result = rename(
        &e,
        json!({"pathInProject":"a/UsersImpl.java","symbolName":"load","newName":"fetch"}),
    )
    .await?;
    assert_eq!(result["applied"], true, "{result}");
    assert_eq!(result["affects"]["files"], 4);
    let read = |path: &str| fs::read_to_string(dir.path().join(path)).unwrap();
    assert!(read("a/Users.java").contains("fetch("));
    assert!(read("a/Use.java").contains("api.fetch(2);local.fetch(0);load();"));
    assert_eq!(read("resources/db.xml"), xml.replacen("load", "fetch", 1));
    assert_eq!(read("resources/other.xml"), other);
    Ok(())
}

#[tokio::test]
async fn type_rename_includes_constructor_import_and_filename() -> Result<()> {
    let (dir, e) = sample(&[
        (
            "a/Foo.java",
            "package a; public class Foo { public Foo(){} public Foo copy(){return new Foo();} }",
        ),
        (
            "b/Caller.java",
            "package b; import a.Foo; class Caller { Foo value = new Foo(); }",
        ),
    ])?;
    let result = rename(
        &e,
        json!({"pathInProject":"a/Foo.java","symbolName":"Foo","newName":"Bar"}),
    )
    .await?;
    assert_eq!(
        result["renamedFile"],
        json!({"previousPath":"a/Foo.java","path":"a/Bar.java"}),
        "{result}"
    );
    assert!(!dir.path().join("a/Foo.java").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("a/Bar.java"))?,
        "package a; public class Bar { public Bar(){} public Bar copy(){return new Bar();} }"
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("b/Caller.java"))?,
        "package b; import a.Bar; class Caller { Bar value = new Bar(); }"
    );
    Ok(())
}

#[tokio::test]
async fn reject_conflicts_and_name_capture_and_ambiguous_references_before_writes() -> Result<()> {
    let java = "class A { int value; void log(String s){} void log(Integer i){} void run(Integer i) { int target=0; log(null); int x=value; } }";
    let (dir, e) = sample(&[("A.java", java)])?;
    for (name, new, context, kind) in [
        ("run", "log", "void run(Integer", "conflicts_found"),
        ("log", "print", "void log(String", "conflicts_found"),
        ("value", "target", "int value", "conflicts_found"),
        ("value", "class", "int value", "new_name_invalid"),
        ("value", "value", "int value", "new_name_matches_current"),
    ] {
        let result=rename(&e,json!({"pathInProject":"A.java","symbolName":name,"newName":new,"contextSnippet":context})).await?;
        assert_eq!(result["error"]["kind"], kind, "{result}");
        assert_eq!(result["applied"], false);
        assert_eq!(fs::read_to_string(dir.path().join("A.java"))?, java);
    }
    Ok(())
}

#[tokio::test]
async fn batches_merge_in_one_source_and_a_conflict_prevents_the_whole_batch() -> Result<()> {
    let java = "class Counter { int v; int value(){return v;} int read(){return value();} }";
    let (dir, e) = sample(&[("Counter.java", java)])?;
    let path = dir.path().join("Counter.java");
    let mut batch = json!({"renames":[
        {"pathInProject":"Counter.java","symbolName":"v","newName":"total"},
        {"pathInProject":"Counter.java","symbolName":"value","newName":"read"}
    ],"preview":false});
    let result = e
        .call("batch_refactor", batch.clone(), Default::default())
        .await?;
    assert_eq!(result["ok"], false);
    assert_eq!(fs::read_to_string(&path)?, java);
    batch["renames"][1]["newName"] = json!("getTotal");
    batch["preview"] = json!(true);
    let result = e
        .call("batch_refactor", batch.clone(), Default::default())
        .await?;
    assert!(
        result["diff"]
            .as_str()
            .unwrap()
            .contains("getTotal(){return total;}")
    );
    assert_eq!(result["applied"], false);
    assert_eq!(fs::read_to_string(&path)?, java);
    batch["preview"] = json!(false);
    let result = e.call("batch_refactor", batch, Default::default()).await?;
    assert_eq!(result["applied"], true);
    assert!(
        fs::read_to_string(path)?
            .contains("getTotal(){return total;} int read(){return getTotal();}")
    );
    Ok(())
}

#[tokio::test]
async fn sdk_return_descriptors_bind_java8_nested_calls_without_renaming_other_overloads()
-> Result<()> {
    let source = r#"package app;
import java.time.LocalDate;
import java.nio.charset.StandardCharsets;
public class Names {
    static int accept(String value) {return 1;}
    static int accept(int value) {return 2;}
    static int accept(LocalDate value) {return 3;}
    static int accept(byte[] value) {return 4;}
    public static void main(String[] args) {
        int n=accept(String.valueOf(5))+accept(Integer.parseInt("123"));
        n+=accept("abc".trim().toUpperCase());
        n+=accept(LocalDate.parse("2000-01-01").plusDays(1));
        n+=accept("string".getBytes(StandardCharsets.UTF_8));
        System.out.println(n);
    }
}"#;
    let (root, e) = sample(&[("app/Names.java", source)])?;
    for (index, next, count) in [
        (1, "text", 2),
        (1, "number", 1),
        (1, "date", 1),
        (1, "bytes", 1),
    ] {
        let result = rename(
            &e,
            json!({"pathInProject":"app/Names.java","symbolName":"accept",
            "newName":next,"targetIndex":index}),
        )
        .await?;
        assert_eq!(result["applied"], true, "{result}");
        assert_eq!(result["affects"]["usages"], count, "{result}");
    }
    let text = fs::read_to_string(root.path().join("app/Names.java"))?;
    assert!(
        text.contains("text(String.valueOf(5))+number(Integer.parseInt"),
        "{text}"
    );
    assert!(text.contains("date(LocalDate.parse"));
    assert!(text.contains("bytes(\"string\".getBytes"));
    let report = e
        .call(
            "execute_run_configuration",
            json!({"filePath":"app/Names.java","line":9}),
            Default::default(),
        )
        .await?;
    assert_eq!(report["exitCode"], 0, "{report}");
    assert_eq!(report["output"], "11\n");
    Ok(())
}

#[tokio::test]
async fn similarly_named_project_class_shadows_platform_return_inference() -> Result<()> {
    let source = r#"package app;
class Integer { static String parseInt(String x) {return x;} }
class Shadow {
    void write(int n) {}
    void write(String n) {}
    void run() {write(Integer.parseInt("42"));}
}"#;
    let (root, e) = sample(&[("app/Shadow.java", source)])?;
    let report=rename(&e,json!({"pathInProject":"app/Shadow.java","symbolName":"write","targetIndex":2,"newName":"writeText"})).await?;
    assert_eq!(report["applied"], true, "{report}");
    let text = fs::read_to_string(root.path().join("app/Shadow.java"))?;
    assert!(text.contains("writeText(Integer.parseInt"), "{text}");
    assert!(text.contains("void write(int n)"));
    Ok(())
}

#[tokio::test]
async fn erased_array_rank_and_type_variable_bounds_control_rename_collisions() -> Result<()> {
    let src = "class A { void pass(Class<?>[] xs){} void old(Class<?> x){} void run(){old(String.class); pass(new Class<?>[0]);} }";
    let (root, e) = sample(&[("A.java", src)])?;
    let req = json!({"pathInProject":"A.java","symbolName":"old","newName":"pass"});
    let result = rename(&e, req.clone()).await?;
    assert_eq!(result["applied"], true, "{result}");
    assert_eq!(
        fs::read_to_string(root.path().join("A.java"))?,
        src.replace("old(", "pass(")
    );
    for body in [
        "class A { <N extends Number> void pass(N x){} void old(Number x){} }",
        "class A<N extends Number> { void pass(N[] xs){} void old(java.lang.Number... xs){} }",
        "class A { <T> void pass(T v){} void old(Object o){} }",
        "class A { void pass(java.util.List<String[]> v){} void old(java.util.List<Object> o){} }",
    ] {
        let (root, e) = sample(&[("A.java", body)])?;
        let result = rename(&e, req.clone()).await?;
        assert_eq!(
            result["error"]["kind"], "conflicts_found",
            "{body} {result}"
        );
        assert_eq!(fs::read_to_string(root.path().join("A.java"))?, body);
    }
    Ok(())
}

#[tokio::test]
async fn array_components_bind_to_the_relevant_overload() -> Result<()> {
    let src = "class A { void use(Object o){} void use(Object[] a){} void run(){ use(new String[2]); use(new int[1][2]); use(new int[3]); } }";
    let (root, e) = sample(&[("A.java", src)])?;
    let result=rename(&e,json!({"pathInProject":"A.java","symbolName":"use","newName":"process","contextSnippet":"void use(Object[]"})).await?;
    assert_eq!(result["applied"], true, "{result}");
    let edited = fs::read_to_string(root.path().join("A.java"))?;
    assert!(
        edited.contains("process(new String[2]); process(new int[1][2]); use(new int[3]);"),
        "{edited}"
    );
    Ok(())
}

mod anonymous;
mod class_lookup;
mod dispatch;
mod inherited_types;
mod receivers;
mod reflection;

#[tokio::test]
async fn unicode_escape_method_rename_updates_bound_names_and_preserves_comments_and_literals()
-> Result<()> {
    let java = r#"class Escape {
    int \u8ba1\u7b97(int n){return n+1;}
    int use(){return 计算(1) + \u8ba1\u7b97(2);}
    String sample="\u8ba1\u7b97"; // 计算
}"#;
    let (root, engine) = sample(&[("Escape.java", java)])?;
    let mut request =
        json!({"pathInProject":"Escape.java","symbolName":"计算","newName":"next","preview":true});
    let preview = rename(&engine, request.clone()).await?;
    assert_eq!(preview["ok"], true, "{preview}");
    assert_eq!(preview["affects"], json!({"files":1,"usages":2}));
    assert_eq!(fs::read_to_string(root.path().join("Escape.java"))?, java);
    request["preview"] = json!(false);
    assert_eq!(rename(&engine, request).await?["applied"], true);
    let result = fs::read_to_string(root.path().join("Escape.java"))?;
    assert!(result.contains("int next(int n)"), "{result}");
    assert!(result.contains("return next(1) + next(2);"), "{result}");
    assert!(
        result.contains(r#"String sample="\u8ba1\u7b97"; // 计算"#),
        "{result}"
    );
    Ok(())
}
