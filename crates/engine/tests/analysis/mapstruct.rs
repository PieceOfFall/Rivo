//! Explicit and implicit MapStruct mappings across a Java 8 workspace.
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

const MAPPER: &str = r#"package model;
import org.mapstruct.*;
@Mapper public interface Converter {
    @Mappings({
        @Mapping(source="person.address.town", target="city"),
        @Mapping(target="note", constant="town")
    })
    View map(Person person);

    @Mapping(target="city", source="address.town")
    void update(Person person, @MappingTarget View dto);
}"#;
fn project(mapper: &str) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    for (name, code) in [
        (
            "Person",
            "package model; public class Person { public Place address; public int age; }",
        ),
        (
            "Place",
            "package model; import lombok.*; @Data public class Place { private String town; }",
        ),
        (
            "View",
            "package model; public class View { public String city; public int age; public String note; }",
        ),
        ("Converter", mapper),
        (
            "Use",
            "package model; class Use { View show(Converter m, Person p) { return m.map(p); } }",
        ),
    ] {
        fs::write(root.path().join(format!("{name}.java")), code)?;
    }
    let engine = Engine::new(
        &[root.path().into()],
        Config {
            enhanced: true,
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    Ok((root, engine))
}
async fn call(e: &Arc<Engine>, tool: &str, params: Value) -> Result<Value> {
    e.call(tool, params, Default::default()).await
}

#[tokio::test]
async fn nested_paths_update_targets_and_constants_have_distinct_bindings() -> Result<()> {
    let (root, e) = project(MAPPER)?;
    let found = call(&e, "find_usages", json!({"symbolFqn":"model.Place.town"})).await?;
    assert_eq!(found["total"], 2, "{found}");
    for row in found["items"].as_array().unwrap() {
        assert_eq!(row["filePath"], "Converter.java");
        assert_eq!(row["kind"], "MapStructSource");
        let line = row["startLine"].as_u64().unwrap() as usize;
        let col = row["startColumn"].as_u64().unwrap() as usize;
        assert!(MAPPER.lines().nth(line - 1).unwrap()[col - 1..].starts_with("town"));
        let info = call(
            &e,
            "get_symbol_info",
            json!({"filePath":"Converter.java","line":line,"column":col}),
        )
        .await?;
        assert_eq!(info["symbolInfo"]["declarationFile"], "Place.java");
    }
    let target = call(&e, "find_usages", json!({"symbolFqn":"model.View.city"})).await?;
    assert_eq!(target["total"], 2);
    assert_eq!(target["items"][1]["kind"], "MapStructTarget");
    let query = json!({"pathInProject":"Place.java","symbolName":"town","newName":"district"});
    let preview = call(&e, "preview_refactoring", query.clone()).await?;
    assert_eq!(
        preview["affects"],
        json!({"usages":2,"files":2}),
        "{preview}"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("Converter.java"))?,
        MAPPER
    );
    let edit = call(&e, "rename_refactoring", query).await?;
    assert_eq!(edit["applied"], true, "{edit}");
    let result = fs::read_to_string(root.path().join("Converter.java"))?;
    assert_eq!(result, MAPPER.replace("address.town", "address.district"));
    let recheck = call(
        &e,
        "find_usages",
        json!({"symbolFqn":"model.Place.district"}),
    )
    .await?;
    assert_eq!(recheck["total"], 2);
    Ok(())
}

#[tokio::test]
async fn mapping_explanations_and_impact_follow_implicit_and_explicit_properties() -> Result<()> {
    let (root, e) = project(MAPPER)?;
    let tool = "trace_mapstruct";
    let output = call(&e, tool, json!({"symbolFqn":"model.Place.town"})).await?;
    assert_eq!(output["total"], 2, "{output}");
    let row = &output["items"][0];
    assert_eq!(row["method"]["symbol"], "model.Converter.map(Person)");
    assert_eq!(row["source"]["path"], "person.address.town");
    assert_eq!(row["source"]["segments"][2]["symbol"], "model.Place.town");
    assert_eq!(row["target"]["segments"][0]["symbol"], "model.View.city");
    assert_eq!(output["items"][1]["update"], true);
    let implicit = call(&e, tool, json!({"symbolFqn":"model.Person.age","limit":1})).await?;
    assert_eq!(implicit["total"], 2, "{implicit}");
    assert_eq!(implicit["nextOffset"], 1);
    assert_eq!(implicit["items"][0]["rule"], "implicit");
    let impact = call(
        &e,
        "analyze_impact",
        json!({"symbolFqn":"model.Place.town"}),
    )
    .await?;
    let hops = impact["affected"].as_array().unwrap();
    assert!(
        hops.iter()
            .any(|v| v["symbol"] == "model.Converter.map(Person)" && v["reason"] == "mapstruct"),
        "{impact}"
    );
    assert!(
        hops.iter()
            .any(|v| v["symbol"] == "model.Use.show(Converter,Person)"),
        "{impact}"
    );
    let before = fs::read_to_string(root.path().join("Person.java"))?;
    let reject = call(
        &e,
        "rename_refactoring",
        json!({"pathInProject":"Person.java","symbolName":"age","newName":"years"}),
    )
    .await?;
    assert_eq!(reject["ok"], false, "{reject}");
    assert!(
        reject["conflicts"][0]["description"]
            .as_str()
            .unwrap()
            .contains("implicit")
    );
    assert_eq!(fs::read_to_string(root.path().join("Person.java"))?, before);
    let strict = Engine::new(&[root.path().into()], Default::default())?;
    assert!(!strict.exposed(tool));
    Ok(())
}

#[tokio::test]
async fn annotation_sites_support_utf16_selection_and_parameter_rename() -> Result<()> {
    let src = r#"package model;
import org.mapstruct.*;
@Mapper interface Converter {
    @Mapping(target="city", defaultValue="🌏", source="person.address.town")
    View map(Person person, @Context Person context);
}"#;
    let (root, e) = project(src)?;
    let row = src.lines().nth(3).unwrap();
    let column = |name: &str| row[..row.find(name).unwrap()].encode_utf16().count() + 1;
    let position = json!({"filePath":"Converter.java","line":4,"column":column("town")});
    let located = call(&e, "find_usages", position).await?;
    assert_eq!(located["target"]["symbol"], "model.Place.town");
    assert_eq!(located["items"][0]["startColumn"], column("town"));
    let result = call(
        &e,
        "rename_refactoring",
        json!({"pathInProject":"Converter.java","line":4,"column":column("person"),
        "symbolName":"person","newName":"input"}),
    )
    .await?;
    assert_eq!(result["applied"], true, "{result}");
    assert_eq!(
        fs::read_to_string(root.path().join("Converter.java"))?,
        src.replace("person", "input")
    );
    let again = call(
        &e,
        "trace_mapstruct",
        json!({"symbolFqn":"model.Place.town"}),
    )
    .await?;
    assert_eq!(again["items"][0]["source"]["path"], "input.address.town");
    Ok(())
}

#[tokio::test]
async fn explicit_bean_methods_preserve_acronyms_and_ignore_other_mapper_plugins() -> Result<()> {
    let src = r#"package model;
import org.mapstruct.*;
@Mapper interface Converter {
    @BeanMapping(ignoreByDefault=true)
    @Mapping(target="note", source="URL")
    View map(Person person);
}"#;
    let (dir, e) = project(src)?;
    fs::write(
        dir.path().join("Person.java"),
        "package model; public class Person {public int age; public String getURL(){return \"x\";}}",
    )?;
    fs::write(
        dir.path().join("Other.java"),
        src.replace("org.mapstruct.*", "org.apache.ibatis.annotations.Mapper")
            .replace("Converter", "Other"),
    )?;
    let report = call(&e, "trace_mapstruct", json!({})).await?;
    assert_eq!(report["total"], 1, "{report}");
    assert_eq!(
        report["items"][0]["source"]["segments"][0]["symbol"],
        "model.Person.getURL()"
    );
    let result = call(
        &e,
        "rename_refactoring",
        json!({"pathInProject":"Person.java","symbolName":"getURL","newName":"getAddress"}),
    )
    .await?;
    assert_eq!(result["applied"], true, "{result}");
    assert!(fs::read_to_string(dir.path().join("Converter.java"))?.contains("source=\"address\""));
    assert!(fs::read_to_string(dir.path().join("Other.java"))?.contains("source=\"URL\""));
    Ok(())
}

#[tokio::test]
async fn spring_component_models_use_the_generated_name_without_giving_every_mapper_a_bean()
-> Result<()> {
    let (dir, e) = project(MAPPER)?;
    let plain = call(&e, "find_spring_beans", json!({"type":"model.Converter"})).await?;
    assert_eq!(plain["total"], 0, "{plain}");
    // A Rivo edit invalidates the current revision synchronously.
    let patch = concat!(
        "*** Begin Patch\n*** Update File: Converter.java\n@@\n",
        "-@Mapper public interface Converter {\n",
        "+@Mapper(componentModel=MappingConstants.ComponentModel.SPRING) public interface Converter {\n",
        "*** End Patch\n"
    );
    call(&e, "apply_patch", json!({"patch":patch})).await?;
    let generated = call(&e, "find_spring_beans", json!({"type":"model.Converter"})).await?;
    assert_eq!(generated["total"], 1, "{generated}");
    assert_eq!(generated["beans"][0]["name"], "converterImpl");
    assert_eq!(generated["beans"][0]["origin"], "MapStruct");
    // An external write may precede the OS watch event. Reconcile explicitly.
    fs::write(
        dir.path().join("Converter.java"),
        MAPPER.replace("@Mapper public", "@Mapper(componentModel=\"spring\", implementationName=\"Generated<CLASS_NAME>\") public"),
    )?;
    call(&e, "index_project", json!({})).await?;
    let renamed = call(
        &e,
        "find_spring_beans",
        json!({"name":"generatedConverter"}),
    )
    .await?;
    assert_eq!(renamed["total"], 1, "{renamed}");
    Ok(())
}
