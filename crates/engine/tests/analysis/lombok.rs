//! Generated Java methods must stay linked to source fields across revisions.
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

fn model(source: &str, consumer: &str) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("Model.java"), source)?;
    fs::write(root.path().join("Use.java"), consumer)?;
    let e = Engine::new(
        &[root.path().to_owned()],
        Config {
            enhanced: true,
            profile: Profile::Development,
            ..Config::default()
        },
    )?;
    Ok((root, e))
}

async fn usages(e: &Arc<Engine>, name: &str) -> Result<Value> {
    e.call(
        "find_usages",
        json!({"symbolFqn":format!("model.Model.{name}")}),
        Default::default(),
    )
    .await
}

async fn rename(e: &Arc<Engine>, name: &str, target: &str) -> Result<Value> {
    e.call(
        "rename_refactoring",
        json!({"pathInProject":"Model.java","symbolName":name,"newName":target}),
        Default::default(),
    )
    .await
}

#[tokio::test]
async fn chained_boolean_and_fluent_names_are_renamed_by_role() -> Result<()> {
    let (dir, e) = model(
        r#"package model;
import lombok.Data;
import lombok.experimental.Accessors;
@Data @Accessors(chain=true)
class Model {
    private boolean isOpen;
    @Accessors(fluent=true, prefix={"m","_"}) private String mTitle;
}"#,
        r#"package model;
class Use {
    String show(Model m) {
        m.setOpen(true).title("hello");
        return m.isOpen() ? m.title() : "closed";
    }
}"#,
    )?;
    for (old, new) in [("isOpen", "ready"), ("mTitle", "mCaption")] {
        assert_eq!(usages(&e, old).await?["total"], 2);
        let applied = rename(&e, old, new).await?;
        assert_eq!(applied["applied"], true, "{applied}");
        assert_eq!(usages(&e, new).await?["total"], 2);
    }
    let src = fs::read_to_string(dir.path().join("Use.java"))?;
    assert!(
        src.contains("m.setReady(true).caption(\"hello\")")
            && src.contains("m.isReady() ? m.caption()"),
        "{src}"
    );
    Ok(())
}

#[tokio::test]
async fn disabled_members_unrelated_annotations_and_wrong_arguments_do_not_bind() -> Result<()> {
    let (_dir, e) = model(
        r#"package model;
import lombok.*;
@Data
class Model {
    @Getter(AccessLevel.NONE) String token;
    @Setter(lombok.AccessLevel.NONE) int fixed;
    final int code=1;
    @Getter boolean ready;
}"#,
        r#"package model;
class Use {
    void f(Model m){
        m.getToken(); m.setToken("ok");
        m.getFixed(); m.setFixed(4);
        m.setCode(4); m.getCode();
        m.getReady(); m.isReady(); m.setReady("bad");
    }
}"#,
    )?;
    for symbol in ["token", "fixed", "code", "ready"] {
        let refs = usages(&e, symbol).await?;
        assert_eq!(refs["total"], 1, "{symbol} {refs}");
    }
    let (_temp, e) = model(
        "package model; import demo.Data; @Data class Model { String name; }",
        "package model; class Use { String get(Model m){return m.getName();} }",
    )?;
    assert_eq!(usages(&e, "name").await?["total"], 0);
    Ok(())
}

#[tokio::test]
async fn builder_field_wither_and_bound_method_references_are_consistent() -> Result<()> {
    let (dir, e) = model(
        r#"package model;
import lombok.*;
@Value @With @Builder(toBuilder=true, setterPrefix="put")
class Model { String title; }"#,
        r#"package model;
class Use {
    String f(){
        Model m = Model.builder().putTitle("a").build();
        java.util.function.Supplier<String> read = m::getTitle;
        Model copy = m.toBuilder().putTitle("b").build();
        return copy.withTitle(read.get()).getTitle();
    }
}"#,
    )?;
    let before = usages(&e, "title").await?;
    assert_eq!(before["total"], 5, "{before}");
    let result = rename(&e, "title", "caption").await?;
    assert_eq!(result["applied"], true, "{result}");
    let edited = fs::read_to_string(dir.path().join("Use.java"))?;
    assert_eq!(edited.matches("putCaption").count(), 2);
    assert!(
        edited.contains("m::getCaption")
            && edited.contains("copy.withCaption(read.get()).getCaption()"),
        "{edited}"
    );
    Ok(())
}

#[tokio::test]
async fn generated_member_collision_or_loss_cancels_all_edits() -> Result<()> {
    for (name, target) in [("mTitle", "mName"), ("mTitle", "label")] {
        let source = r#"package model;
import lombok.Getter;
import lombok.experimental.Accessors;
@Getter @Accessors(prefix="m")
class Model {
    String mTitle;
    public String getName() {return "other";}
}"#;
        let usage = "package model; class Use { String use(Model m){return m.getTitle();} }";
        let (dir, e) = model(source, usage)?;
        let failed = rename(&e, name, target).await?;
        assert_eq!(failed["ok"], false, "{failed}");
        assert_eq!(fs::read_to_string(dir.path().join("Model.java"))?, source);
        assert_eq!(fs::read_to_string(dir.path().join("Use.java"))?, usage);
    }
    Ok(())
}

#[tokio::test]
async fn member_inspection_connects_generated_signatures_to_real_fields() -> Result<()> {
    let (root, e) = model(
        r#"package model;
import lombok.*;
@Data @Builder(toBuilder=true)
class Model {
    private boolean isActive;
    @Setter(AccessLevel.NONE) private String id;
}"#,
        "package model; class Use {}",
    )?;
    let name = "inspect_generated_members";
    let run = |args| e.call(name, args, Default::default());
    let out = run(json!({"symbolFqn":"model.Model"})).await?;
    assert_eq!(out["total"], 5, "{out}");
    assert_eq!(out["builder"]["className"], "model.Model.ModelBuilder");
    let members = out["members"].as_array().unwrap();
    let m = members.iter().find(|v| v["name"] == "setActive").unwrap();
    assert_eq!(m["field"]["symbol"], "model.Model.isActive");
    assert_eq!(m["field"]["line"], 5);
    assert_eq!(m["returnType"], "void");
    assert_eq!(m["parameterTypes"], json!(["boolean"]));
    assert!(!members.iter().any(|v| v["name"] == "setId"));
    let page = run(json!({"symbolFqn":"model.Model.id","limit":1})).await?;
    assert_eq!(page["nextOffset"], 1);
    assert_eq!(page["members"][0]["returnType"], "java.lang.String");
    let last = run(json!({"symbolFqn":"model.Model.id","offset":1})).await?;
    assert_eq!(last["members"][0]["role"], "builderSetter");
    assert_eq!(last["members"][0]["returnType"], "model.Model.ModelBuilder");
    let strict = Engine::new(&[root.path().into()], Config::default())?;
    assert!(!strict.exposed(name));
    Ok(())
}
