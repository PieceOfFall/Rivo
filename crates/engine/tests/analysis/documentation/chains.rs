//! Call resolution through ambiguous and erroneous expressions, in source and Java snippets.
use super::{Result, fs, json, markup::setup};

const CHAINS: &str =
    include_str!("../../../../../tests/fixtures/navigation/javadoc/ChainRecovery.java");

#[tokio::test]
async fn snippet_chains_keep_the_expression_type_independent_of_the_overload_target() -> Result<()>
{
    let (root, engine) = setup()?;
    let file = "src/check/ChainRecovery.java";
    fs::write(root.path().join(file), CHAINS)?;
    let ty = "check.ChainRecovery";
    let map = "check.ChainRecovery#map(java.util.function.Function, java.util.concurrent.Executor)";
    let finish = "check.ChainRecovery#finish()";
    let from = "check.ChainRecovery#from(check.ChainRecovery)";
    for (method, targets) in [
        ("Missing", vec![ty]),
        ("From", vec![ty, map, map, finish]),
        ("Same", vec![ty, map, map, finish]),
        ("Different", vec![ty]),
        (
            "Single",
            vec![ty, "check.ChainRecovery#single(check.Handle)", map, finish],
        ),
        ("Shared", vec![ty, "check.Common#complete()"]),
        ("Null", vec![ty, finish]),
        ("Specific", vec![ty, from, finish]),
        ("WrongArity", vec![ty, finish]),
        ("Unknown", vec![ty, from, finish]),
    ] {
        let (line, text) = CHAINS
            .lines()
            .enumerate()
            .find(|(_, s)| s.contains(&format!("void show{method}(")))
            .unwrap();
        let response = engine
            .call(
                "get_symbol_info",
                json!({"filePath":file,"line":line+1,"column":text.find('(').unwrap()}),
                Default::default(),
            )
            .await?;
        let example = response["documentation"]
            .as_str()
            .unwrap()
            .split_once("Example.")
            .unwrap()
            .1;
        let links = example
            .split("](psi_element://")
            .skip(1)
            .map(|s| {
                let i = s.find(')').unwrap();
                &s[..i + usize::from(s[..i].contains('('))]
            })
            .collect::<Vec<_>>();
        assert_eq!(links, targets, "{method}: {example}");
    }
    Ok(())
}

#[tokio::test]
async fn snippet_chains_count_only_resolved_calls_in_each_expression() -> Result<()> {
    check_sequence(None).await?;
    check_sequence(Some(false)).await?;
    check_sequence(Some(true)).await
}

async fn check_sequence(reverse: Option<bool>) -> Result<()> {
    let (root, engine) = setup()?;
    let file = "src/check/ChainRecovery.java";
    fs::write(root.path().join(file), CHAINS)?;
    if let Some(reverse) = reverse {
        let mut docs = CHAINS
            .lines()
            .enumerate()
            .filter(|(_, text)| text.contains("public abstract void show"))
            .collect::<Vec<_>>();
        if reverse {
            docs.reverse();
        }
        for (line, text) in docs {
            engine
                .call(
                    "get_symbol_info",
                    json!({"filePath":file,"line":line+1,"column":text.find('(').unwrap()}),
                    Default::default(),
                )
                .await?;
        }
    }
    let (finished, mapped, single, complete) = match reverse {
        Some(false) => (vec![1, 2, 4, 6, 7, 8, 9], vec![1, 2, 4], 4, 5),
        Some(true) => (vec![0, 1, 2, 3, 5, 7, 8], vec![5, 7, 8], 5, 4),
        None => (vec![1, 2, 4, 5, 6, 7, 8], vec![1, 2, 4], 4, 9),
    };
    for (target, holders, repeated) in [
        ("ChainRecovery.finish", finished, 0),
        ("ChainRecovery.map", mapped, 2),
        ("ChainRecovery.single", vec![single], 0),
        ("Common.complete", vec![complete], 0),
        ("ChainRecovery.same(java.lang.String)", vec![], 0),
        ("ChainRecovery.same(java.lang.Integer)", vec![], 0),
    ] {
        let response=engine.call("analyze_calls",json!({"symbolFqn":format!("check.{target}"),"analysisKind":"INCOMING_CALLS","depth":1}),Default::default()).await?;
        let tree = response.as_str().unwrap();
        let actual = tree
            .lines()
            .skip(1)
            .map(|line| {
                line.split_once("_$$jshell_holder_method$$")
                    .unwrap()
                    .1
                    .split_once('(')
                    .unwrap()
                    .0
                    .parse::<usize>()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, holders, "{tree}");
        assert_eq!(tree.matches("2 usages").count(), repeated, "{tree}");
    }
    Ok(())
}

const REAL: &str =
    include_str!("../../../../../tests/fixtures/navigation/overloads/ChainRecovery.java");

#[tokio::test]
async fn source_chains_resolve_later_calls_without_creating_ambiguous_references() -> Result<()> {
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/ChainRecovery.java"), REAL)?;
    for (target, callers) in [
        (
            "ChainRecovery.finish",
            vec![
                1, 10, 11, 12, 13, 14, 19, 2, 20, 21, 23, 24, 25, 26, 27, 28, 4, 6, 7, 8, 9,
            ],
        ),
        ("ChainRecovery.single", vec![4]),
        ("Common.complete", vec![22, 5]),
        ("ChainRecovery.same(java.lang.String)", vec![]),
        ("ChainRecovery.same(java.lang.Integer)", vec![]),
    ] {
        let tree=engine.call("analyze_calls",json!({"symbolFqn":format!("check.{target}"),"analysisKind":"INCOMING_CALLS","depth":1}),Default::default()).await?;
        let names = tree
            .as_str()
            .unwrap()
            .lines()
            .skip(1)
            .map(|row| {
                row.split_once("test")
                    .unwrap()
                    .1
                    .split_once('(')
                    .unwrap()
                    .0
                    .parse::<usize>()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(names, callers, "{tree}");
    }
    Ok(())
}

#[tokio::test]
async fn source_documentation_preserves_candidates_and_missing_calls() -> Result<()> {
    let (root, engine) = setup()?;
    let file = "src/check/ChainRecovery.java";
    fs::write(root.path().join(file), REAL)?;
    for (index, expected) in [
        (
            0,
            "No candidates found for method call **ChainRecovery.missing(db.user())**.",
        ),
        (
            1,
            concat!(
                "Candidates for method call **ChainRecovery.from(db.user())** are:\n\n",
                "\u{a0}\u{a0}[ChainRecovery<V> from(Handle<V>)](psi_element://check.ChainRecovery#from(check.Handle))\n",
                "\u{a0}\u{a0}[ChainRecovery<V> from(ChainRecovery<V>)](psi_element://check.ChainRecovery#from(check.ChainRecovery))"
            ),
        ),
        (
            6,
            concat!(
                "Candidates for method call **ChainRecovery.same(null)** are:\n\n",
                "\u{a0}\u{a0}[ChainRecovery<Object> same(String)](psi_element://check.ChainRecovery#same(java.lang.String))\n",
                "\u{a0}\u{a0}[ChainRecovery<Object> same(Integer)](psi_element://check.ChainRecovery#same(java.lang.Integer))"
            ),
        ),
    ] {
        let (line, text) = REAL
            .lines()
            .enumerate()
            .find(|(_, s)| s.contains(&format!("void test{index}(")))
            .unwrap();
        let pos = text.find("ChainRecovery.").unwrap() + "ChainRecovery.".len() + 1;
        let out = engine
            .call(
                "get_symbol_info",
                json!({"filePath":file,"line":line+1,"column":pos}),
                Default::default(),
            )
            .await?;
        assert_eq!(out, json!({"documentation":expected}));
    }
    Ok(())
}

#[tokio::test]
async fn generic_inference_keeps_unknown_classes_distinct_from_incompatible_types() -> Result<()> {
    let (root, engine) = setup()?;
    let file = "src/check/ChainRecovery.java";
    fs::write(root.path().join(file), REAL)?;
    for (index, chosen) in [
        (9, true),
        (11, true),
        (12, true),
        (23, false),
        (26, false),
        (27, false),
        (28, false),
    ] {
        let (line, text) = REAL
            .lines()
            .enumerate()
            .find(|(_, s)| s.contains(&format!("void test{index}(")))
            .unwrap();
        let pos = text.find("from(").unwrap() + 1;
        let out = engine
            .call(
                "get_symbol_info",
                json!({"filePath":file,"line":line+1,"column":pos}),
                Default::default(),
            )
            .await?;
        if chosen {
            assert_eq!(out["symbolInfo"]["declarationLine"], 14, "{text}: {out}");
        } else {
            assert!(
                out.get("symbolInfo").is_none()
                    && out["documentation"]
                        .as_str()
                        .unwrap()
                        .starts_with("Candidates for method call"),
                "{text}: {out}"
            );
        }
    }
    Ok(())
}
