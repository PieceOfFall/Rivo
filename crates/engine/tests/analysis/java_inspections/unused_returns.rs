//! UnusedReturnValueLocalInspection visits every usage, including
//! method references and lambda bodies with an inferred target type.
use super::{Result, findings, fs, workspace};

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/inspections/returns/",
            $name,
            ".java"
        ))
    };
}

async fn discarded(file: &str, files: &[(&str, &str)]) -> Result<Vec<String>> {
    let (root, engine) = workspace(files)?;
    let misc = root.path().join(".idea/misc.xml");
    fs::write(
        &misc,
        fs::read_to_string(&misc)?.replace("JDK_1_8", "JDK_17"),
    )?;
    let rows = findings(&engine, file, "warning").await?;
    Ok(rows
        .into_iter()
        .filter(|r| r["inspectionId"] == "UnusedReturnValue")
        .map(|r| {
            let line = r["lineText"].as_str().unwrap();
            let column = r["column"].as_u64().unwrap() as usize;
            line[column - 1..].split_once('(').unwrap().0.to_owned()
        })
        .collect())
}

#[tokio::test]
async fn void_context_is_a_property_of_the_expression_and_its_consumer() -> Result<()> {
    let rows = discarded(
        "Returns",
        &[
            ("Returns.java", sample!("Returns")),
            ("Cross.java", sample!("Cross")),
        ],
    )
    .await?;
    assert_eq!(
        rows,
        [
            "request",
            "standalone",
            "init",
            "step",
            "stepfirst",
            "caseone",
            "blockexpr",
            "lam",
            "lamarg",
            "lamlocal",
            "method",
            "methodarg",
            "methodlocal",
            "lamblock",
            "mixedref",
            "staticref",
            "priv",
            "pack",
            "prot",
            "builder",
            "alloc",
            "getThing",
            "lambdaInt",
            "assign",
            "cast",
            "recursive",
            "otherFile",
        ]
    );
    Ok(())
}

#[tokio::test]
async fn inherited_functional_return_types_distinguish_lambdas_and_method_references() -> Result<()>
{
    let rows = discarded(
        "GenericVoid",
        &[("GenericVoid.java", sample!("GenericVoid"))],
    )
    .await?;
    assert_eq!(rows, ["ret1", "ret2"]);
    Ok(())
}

#[tokio::test]
async fn discard_annotations_and_entry_points_do_not_match_by_short_name() -> Result<()> {
    let rows = discarded("Roles", &[("Roles.java", sample!("Roles"))]).await?;
    assert_eq!(
        rows,
        [
            "tagCanIgnoreReturnValue",
            "tagTest",
            "tagBean",
            "tagGetMapping"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn result_use_requires_a_resolved_target_and_counts_self_references() -> Result<()> {
    let rows = discarded("Nested", &[("Nested.java", sample!("Nested"))]).await?;
    assert_eq!(
        rows,
        ["all", "both", "colliding", "relevant", "old", "again"]
    );
    let rows = discarded("Private", &[("Private.java", sample!("Private"))]).await?;
    assert_eq!(
        rows,
        [
            "self", "also", "pkg", "mutual", "mutual2", "tearDown", "suite"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn can_ignore_follows_qualified_annotations_on_enclosing_and_inherited_types() -> Result<()> {
    let files = [
        ("Owner.java", sample!("Owner")),
        ("Tags.java", sample!("Tags")),
        (
            "Util.java",
            "package org.assertj.core.util; public @interface CanIgnoreReturnValue {}",
        ),
        (
            "New.java",
            "package org.assertj.core.annotation; public @interface CanIgnoreReturnValue {}",
        ),
        (
            "Original.java",
            "package com.google.errorprone.annotations; public @interface CanIgnoreReturnValue {}",
        ),
    ];
    let rows = discarded("Owner", &files).await?;
    assert!(rows.is_empty(), "{rows:?}");
    let rows = discarded("Tags", &files).await?;
    assert_eq!(
        rows,
        [
            "unrelated",
            "foo",
            "jupiter",
            "myOverride",
            "myDeprecated",
            "inline"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn a_callers_context_and_its_functional_target_are_invalidated_independently() -> Result<()> {
    let (root, engine) = workspace(&[
        (
            "Api.java",
            "package tester; public class Api { public int compute() {return 42;} }",
        ),
        (
            "Task.java",
            "package tester; interface Task { void run(); }",
        ),
        (
            "Client.java",
            "package tester; class Client {Task start(Api api){return () -> api.compute();}}",
        ),
    ])?;
    for (output, caller, expected) in [
        ("void", "() -> api.compute()", true),
        ("int", "() -> api.compute()", false),
        ("int", "api::compute", false),
        ("void", "api::compute", true),
        ("void", "() -> {int v = api.compute();}", false),
        ("void", "() -> {api.compute();}", true),
    ] {
        let dir = root.path().join("src/tester");
        fs::write(
            dir.join("Task.java"),
            format!("package tester; interface Task {{ {output} run(); }}"),
        )?;
        fs::write(
            dir.join("Client.java"),
            format!("package tester; class Client {{Task start(Api api){{return {caller};}}}}"),
        )?;
        let rows = findings(&engine, "Api", "warning").await?;
        assert_eq!(
            rows.iter()
                .any(|r| r["inspectionId"] == "UnusedReturnValue"),
            expected,
            "{caller} => {output}: {rows:?}"
        );
    }
    Ok(())
}
