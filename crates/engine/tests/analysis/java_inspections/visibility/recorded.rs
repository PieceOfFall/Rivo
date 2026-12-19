//! Reference positions for the exported, unnamed and package-private
//! variants. Both public tools must return the same diagnostics in order.
use super::{Arc, Config, Engine, Finding, Result, configured, fs, inspect, json, ordinary};
use std::path::Path;

const OPTIONS: &str = r#"<option name="checkModuleApi" value="false"/>
    <option name="checkPublicApi" value="false"/>
    <option name="checkPackageLocal" value="true"/>"#;

fn workspace(
    set: &str,
    files: &[&str],
    with_descriptor: bool,
    options: &str,
) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/inspections/visibility")
        .join(set);
    let dir = configured(options)?;
    let src = dir.path().join("src");
    for name in files {
        let file = src.join(name);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::copy(fixture.join(name), file)?;
    }
    if with_descriptor {
        fs::copy(fixture.join("module-info.java"), src.join("module-info.java"))?;
    }
    let engine = Engine::new(&[dir.path().to_owned()], Config::default())?;
    Ok((dir, engine))
}

async fn check(
    engine: &Arc<Engine>,
    path: &str,
    severity: &str,
    expected: &[Finding],
) -> Result<()> {
    let path = format!("src/{path}");
    let lint = inspect(engine, &path, severity).await?;
    assert_eq!(lint, expected, "lint_files {path}");
    let file = engine
        .call(
            "get_file_problems",
            json!({"filePath": path, "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    assert_ne!(file["timedOut"], true, "{path}");
    let mut rows = Vec::new();
    for issue in file["errors"].as_array().unwrap() {
        let message = issue["description"].as_str().unwrap();
        if message.starts_with("Class '")
            && (message.contains("' is not exported from module '")
                || message.ends_with("' is exposed outside its defined visibility scope"))
        {
            assert_eq!(issue["severity"], severity);
            rows.push((
                issue["line"].as_u64().unwrap(),
                issue["column"].as_u64().unwrap(),
                message.to_owned(),
            ));
        }
    }
    assert_eq!(rows, expected, "get_file_problems {path}");
    Ok(())
}

fn outside(module: &str) -> impl Fn(u64, u64, &str) -> Finding + '_ {
    move |line, column, ty| {
        (
            line,
            column,
            format!("Class '{ty}' is not exported from module '{module}'"),
        )
    }
}

const API: &[&str] = &[
    "api/Surface.java",
    "api/Service.java",
    "api/Locked.java",
    "api/Results.java",
    "api/NonPublic.java",
    "api/Names.java",
    "api/Provider.java",
    "hidden/Detail.java",
    "exportsome/Other.java",
    "api/HostSubclass.java",
];

const DETAIL: &[&str] = &[
    "api/Published.java",
    "qualified/External.java",
    "api/Kind.java",
    "api/Headers.java",
    "api/Chain.java",
    "api/Records.java",
    "api/Owners.java",
    "api/ScopeOrder.java",
];

const TYPES: &[&str] = &[
    "api/Levels.java",
    "api/Inherited.java",
    "api/Other.java",
    "api/other/Exposed.java",
    "api/Decorated.java",
    "api/Suppress.java",
    "api/Scope.java",
];

#[tokio::test]
async fn exported_packages_include_qualified_exports_but_not_opens() -> Result<()> {
    let (_root, engine) = workspace("api", API, true, "")?;
    let hidden = outside("example.surface");
    check(
        &engine,
        "api/Surface.java",
        "WARNING",
        &[
            hidden(8, 12, "Hidden"),
            hidden(10, 20, "Hidden"),
            hidden(11, 12, "Hidden"),
            hidden(11, 26, "Hidden"),
            hidden(11, 43, "Failure"),
            hidden(12, 15, "Hidden"),
            hidden(13, 17, "Hidden"),
            hidden(13, 43, "Hidden"),
            hidden(14, 16, "Hidden"),
            hidden(14, 29, "Hidden"),
            hidden(14, 48, "Hidden"),
            hidden(15, 23, "Hidden"),
            hidden(17, 12, "Detail"),
            hidden(17, 28, "Detail"),
            hidden(18, 12, "hidden.Detail"),
            hidden(19, 12, "hidden.Detail.Inner"),
            hidden(21, 12, "PrivateChild"),
            ordinary(22, 12, "ProtectedChild"),
            hidden(24, 12, "Host.Nested"),
            hidden(27, 46, "PrivateChild"),
            hidden(29, 52, "Hidden"),
            ordinary(30, 40, "PrivateChild"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Service.java",
        "WARNING",
        &[
            hidden(3, 5, "Hidden"),
            hidden(4, 14, "Hidden"),
            hidden(5, 13, "Hidden"),
            hidden(5, 27, "Hidden"),
            hidden(7, 5, "Hidden"),
            hidden(10, 26, "Hidden"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Locked.java",
        "WARNING",
        &[
            ordinary(3, 15, "Hidden"),
            hidden(5, 12, "Hidden"),
            hidden(7, 12, "Nested"),
            hidden(8, 21, "Protected"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Results.java",
        "WARNING",
        &[
            hidden(4, 12, "Hidden"),
            hidden(5, 12, "hidden.Detail"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/NonPublic.java",
        "WARNING",
        &[
            ordinary(5, 12, "Secret"),
            ordinary(7, 16, "Hidden"),
            ordinary(8, 16, "Secret"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Names.java",
        "WARNING",
        &[
            hidden(9, 16, "Hidden"),
            hidden(9, 12, "Box<Hidden>"),
            hidden(10, 21, "Hidden"),
            hidden(10, 17, "Box<Hidden>"),
            hidden(11, 12, "Hidden"),
            hidden(12, 42, "Hidden"),
            hidden(13, 12, "api.Hidden"),
            hidden(14, 23, "Hidden"),
            hidden(15, 18, "Hidden"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Provider.java",
        "WARNING",
        &[
            ordinary(4, 12, "Inside"),
            hidden(5, 15, "Hidden"),
            hidden(7, 37, "Hidden"),
        ],
    )
    .await?;
    check(
        &engine,
        "hidden/Detail.java",
        "WARNING",
        &[
            ordinary(4, 12, "Local"),
            ordinary(4, 23, "Local"),
        ],
    )
    .await?;
    check(
        &engine,
        "exportsome/Other.java",
        "WARNING",
        &[
            hidden(3, 12, "hidden.Detail"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/HostSubclass.java",
        "WARNING",
        &[
            ordinary(4, 12, "ProtectedChild"),
            hidden(6, 12, "PackageChild"),
        ],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn identical_declarations_in_an_unnamed_module_only_use_ordinary_visibility() -> Result<()> {
    let (_root, engine) = workspace("api", API, false, "")?;
    check(
        &engine,
        "api/Surface.java",
        "WARNING",
        &[
            ordinary(8, 12, "Hidden"),
            ordinary(10, 20, "Hidden"),
            ordinary(11, 12, "Hidden"),
            ordinary(11, 26, "Hidden"),
            ordinary(11, 43, "Failure"),
            ordinary(12, 15, "Hidden"),
            ordinary(13, 17, "Hidden"),
            ordinary(13, 43, "Hidden"),
            ordinary(14, 16, "Hidden"),
            ordinary(14, 29, "Hidden"),
            ordinary(14, 48, "Hidden"),
            ordinary(15, 23, "Hidden"),
            ordinary(21, 12, "PrivateChild"),
            ordinary(22, 12, "ProtectedChild"),
            ordinary(27, 46, "PrivateChild"),
            ordinary(29, 52, "Hidden"),
            ordinary(30, 40, "PrivateChild"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Service.java",
        "WARNING",
        &[
            ordinary(3, 5, "Hidden"),
            ordinary(4, 14, "Hidden"),
            ordinary(5, 13, "Hidden"),
            ordinary(5, 27, "Hidden"),
            ordinary(7, 5, "Hidden"),
            ordinary(10, 26, "Hidden"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Locked.java",
        "WARNING",
        &[
            ordinary(3, 15, "Hidden"),
            ordinary(5, 12, "Hidden"),
            ordinary(7, 12, "Nested"),
            ordinary(8, 21, "Protected"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Results.java",
        "WARNING",
        &[
            ordinary(4, 12, "Hidden"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/NonPublic.java",
        "WARNING",
        &[
            ordinary(5, 12, "Secret"),
            ordinary(7, 16, "Hidden"),
            ordinary(8, 16, "Secret"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Names.java",
        "WARNING",
        &[
            ordinary(9, 16, "Hidden"),
            ordinary(9, 12, "Box<Hidden>"),
            ordinary(10, 21, "Hidden"),
            ordinary(10, 17, "Box<Hidden>"),
            ordinary(11, 12, "Hidden"),
            ordinary(12, 42, "Hidden"),
            ordinary(13, 12, "api.Hidden"),
            ordinary(14, 23, "Hidden"),
            ordinary(15, 18, "Hidden"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Provider.java",
        "WARNING",
        &[
            ordinary(4, 12, "Inside"),
            ordinary(5, 15, "Hidden"),
            ordinary(7, 37, "Hidden"),
        ],
    )
    .await?;
    check(
        &engine,
        "hidden/Detail.java",
        "WARNING",
        &[
            ordinary(4, 12, "Local"),
            ordinary(4, 23, "Local"),
        ],
    )
    .await?;
    check(&engine, "exportsome/Other.java", "WARNING", &[]).await?;
    check(
        &engine,
        "api/HostSubclass.java",
        "WARNING",
        &[
            ordinary(4, 12, "ProtectedChild"),
            ordinary(6, 12, "PackageChild"),
        ],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn annotation_elements_enum_bodies_and_records_have_distinct_api_rules() -> Result<()> {
    let (_root, engine) = workspace("detail", DETAIL, true, "")?;
    let hidden = outside("another.app");
    check(
        &engine,
        "api/Published.java",
        "WARNING",
        &[
            hidden(12, 12, "Private"),
            hidden(12, 27, "Private"),
            hidden(13, 12, "Scope.Nested"),
            hidden(14, 28, "Local"),
            hidden(14, 58, "Local"),
            hidden(15, 24, "Local"),
            hidden(16, 12, "External"),
            hidden(17, 12, "Local"),
            hidden(18, 23, "Local"),
            hidden(18, 64, "Failure"),
            hidden(19, 12, "Local"),
            hidden(19, 26, "Local"),
            hidden(23, 12, "Local"),
            hidden(25, 12, "Local"),
            hidden(28, 12, "Local"),
            hidden(29, 26, "Local"),
            hidden(29, 49, "Local"),
            hidden(30, 8, "Local"),
            hidden(31, 8, "Private"),
            hidden(31, 30, "Failure"),
            hidden(33, 17, "Local"),
            hidden(38, 17, "Local"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Kind.java",
        "WARNING",
        &[
            ordinary(5, 15, "Failure"),
            hidden(6, 12, "Inner"),
            hidden(7, 12, "Failure"),
            hidden(7, 33, "Failure"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Headers.java",
        "WARNING",
        &[
            hidden(3, 5, "Choice"),
            hidden(4, 5, "Choice"),
            hidden(5, 21, "Failure"),
            hidden(6, 5, "Choice"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Chain.java",
        "WARNING",
        &[
            hidden(7, 5, "Choice"),
            hidden(7, 18, "Choice"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Records.java",
        "WARNING",
        &[
            hidden(3, 20, "Choice"),
            ordinary(4, 15, "Failure"),
            hidden(5, 12, "Choice"),
        ],
    )
    .await?;
    check(&engine, "api/Owners.java", "WARNING", &[]).await?;
    check(
        &engine,
        "api/ScopeOrder.java",
        "WARNING",
        &[
            hidden(6, 19, "S"),
            hidden(7, 16, "S"),
            hidden(10, 16, "Pkg.S"),
            hidden(14, 9, "Failure"),
            hidden(13, 12, "Box< Failure>"),
            hidden(15, 16, "Failure"),
            hidden(15, 12, "Box<Failure>"),
        ],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn qualified_and_annotated_references_keep_their_own_highlight_and_suppression() -> Result<()> {
    let (_root, engine) = workspace("types", TYPES, true, "")?;
    let hidden = outside("alpha.beta");
    check(
        &engine,
        "api/Levels.java",
        "WARNING",
        &[
            hidden(6, 15, "Item"),
            hidden(6, 25, "Item"),
            ordinary(7, 12, "Shield"),
            hidden(8, 12, "Item"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Inherited.java",
        "WARNING",
        &[
            hidden(4, 12, "Parent.Member"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Other.java",
        "WARNING",
        &[
            hidden(5, 12, "Member"),
            hidden(6, 12, "Other.Member"),
            hidden(7, 12, "Sub"),
            hidden(11, 37, "Item"),
            hidden(11, 43, "Item"),
            hidden(12, 46, "Item"),
            hidden(12, 58, "Item"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Decorated.java",
        "WARNING",
        &[
            hidden(5, 22, "Item"),
            hidden(5, 12, "Impl<@Tag Item>"),
            hidden(6, 26, "Item"),
            hidden(6, 12, "Impl</* ok */ Item>"),
            hidden(7, 17, "Item"),
            hidden(7, 12, "Impl<Item>.@Tag Inner"),
            hidden(8, 17, "Item"),
            hidden(8, 12, "Impl<Item> . Inner"),
            hidden(9, 17, "Item"),
            hidden(10, 121, "Item"),
            hidden(10, 12, "Impl< ..."),
            hidden(11, 132, "Item"),
            hidden(
                11,
                12,
                concat!(
                    "Impl<List<List<List<List<List<List<List<List<List<",
                    "List<List<List<List<List<List<List<List<List<List<...",
                ),
            ),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Suppress.java",
        "WARNING",
        &[
            hidden(9, 12, "Item"),
            hidden(15, 10, "Item"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/Scope.java",
        "WARNING",
        &[
            hidden(3, 24, "Item"),
            hidden(4, 12, "Item"),
            hidden(6, 16, "Item"),
            hidden(9, 16, "Item"),
        ],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn package_members_follow_the_configured_visibility_and_severity() -> Result<()> {
    let (_root, engine) = workspace("detail", DETAIL, true, OPTIONS)?;
    check(
        &engine,
        "api/Published.java",
        "ERROR",
        &[
            ordinary(11, 5, "Private"),
            ordinary(11, 21, "Private"),
        ],
    )
    .await?;
    check(&engine, "api/Kind.java", "ERROR", &[]).await?;
    check(&engine, "api/Headers.java", "ERROR", &[]).await?;
    check(&engine, "api/Chain.java", "ERROR", &[]).await?;
    check(&engine, "api/Records.java", "ERROR", &[]).await?;
    check(
        &engine,
        "api/Owners.java",
        "ERROR",
        &[
            ordinary(10, 16, "Leaf"),
            ordinary(11, 16, "Leaf"),
            ordinary(11, 26, "Leaf"),
        ],
    )
    .await?;
    check(
        &engine,
        "api/ScopeOrder.java",
        "ERROR",
        &[
            ordinary(5, 9, "S"),
        ],
    )
    .await?;
    Ok(())
}
