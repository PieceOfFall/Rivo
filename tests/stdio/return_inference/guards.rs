//! Same-source controls for the call matcher and delegate mapping.
use super::{Client, Result, fs, json, sdk_project};
const PRECONDITIONS: &str =
    include_str!("../../fixtures/navigation/returns/guards/Preconditions.java");
const VALIDATE: &str = include_str!("../../fixtures/navigation/returns/guards/Validate.java");
const SHAPES: &str = include_str!("../../fixtures/navigation/returns/guards/Shapes.java");

fn query(source: &str, class: &str, cases: &[(&str, &[&str])]) -> Result<()> {
    let dir = sdk_project()?;
    let pkg = source
        .lines()
        .next()
        .unwrap()
        .trim_start_matches("package ")
        .trim_end_matches(';');
    let folder = format!("src/{}", pkg.replace('.', "/"));
    let path = format!("{folder}/{class}.java");
    fs::create_dir_all(dir.path().join(&folder))?;
    fs::write(dir.path().join(&path), source)?;
    let mut mcp = Client::new(dir.path(), &[])?;
    let mut diffs = Vec::new();
    for (i, (token, expected)) in cases.iter().enumerate() {
        let (line, column) = source
            .lines()
            .enumerate()
            .find_map(|(i, l)| l.find(token).map(|j| (i + 1, j + 1)))
            .unwrap_or_else(|| panic!("{token}"));
        let reply = mcp.call(
            2 + i as i32,
            "get_symbol_info",
            json!({"filePath":path,"line":line,"column":column}),
        )?;
        assert_ne!(reply["isError"], true, "{reply}");
        let doc = reply["structuredContent"]["documentation"]
            .as_str()
            .unwrap()
            .replace('\u{a0}', " ");
        let method = token.split('(').next().unwrap();
        assert!(doc.contains(&format!("{method}(")), "{doc}");
        let actual = doc
            .split("_@")
            .skip(1)
            .filter_map(|s| s.split_once("_[").map(|r| r.0))
            .collect::<Vec<_>>();
        if &actual[..] != *expected {
            diffs.push(format!("{token} {actual:?} expected {expected:?}"));
        }
    }
    assert!(diffs.is_empty(), "{pkg}.{class}\n{}", diffs.join("\n"));
    Ok(())
}

#[test]
fn library_contracts_use_the_resolved_declaration_and_arity() -> Result<()> {
    let check = r#"Contract(value = "false -> fail", pure = true)"#;
    let param = r#"Contract(value = "_ -> param1", pure = true)"#;
    let guard = r#"Contract(value = "null -> fail; _ -> param1", pure = true)"#;
    query(
        PRECONDITIONS,
        "Preconditions",
        &[
            (
                "checkState(boolean condition, String",
                &[r#"Contract(value = "false, _, _ -> fail", pure = true)"#],
            ),
            ("checkState(boolean condition)", &[check]),
            ("checkState()", &[]),
            ("checkState(boolean condition, Object", &[]),
            (
                "checkArgument(",
                &[r#"Contract(value = "false, _ -> fail", pure = true)"#],
            ),
            ("checkNotNull(T", &[guard]),
            (
                "checkNotNull(Object x, String message,",
                &[r#"Contract(value = "null, _, _ -> fail; _, _, _ -> param1", pure = true)"#],
            ),
            (
                "checkNotNull(Object x, String message)",
                &[
                    r#"Contract(value = "null, _ -> fail; _, _ -> param1", pure = true)"#,
                    "NotNull",
                ],
            ),
            (
                "checkNotNull(Object x, int",
                &[r#"Contract(value = "_, _ -> param1", pure = true)"#],
            ),
            ("checkNotNull(int", &[guard]),
            ("checkOther(", &[]),
            ("testCall(", &[check]),
            (
                "testNonNull(",
                &[r#"Contract(value = "null -> fail; !null -> param1", pure = true)"#],
            ),
        ],
    )?;
    query(
        &PRECONDITIONS.replace("com.google.common.base", "tester"),
        "Preconditions",
        &[
            ("checkState(boolean condition, String", &[]),
            ("checkNotNull(T", &[param]),
            ("checkArgument(", &[]),
        ],
    )?;
    for (pkg, class) in [
        ("org.apache.commons.lang3", "Validate"),
        ("org.apache.commons.lang", "Validate"),
        ("org.springframework.util", "Assert"),
    ] {
        query(
            &VALIDATE
                .replace("org.apache.commons.lang3", pkg)
                .replace("Validate", class),
            class,
            &[
                (
                    "isTrue(",
                    &[r#"Contract(value = "false, _ -> fail", pure = true)"#],
                ),
                ("state(boolean", &[check]),
                ("state()", &[]),
                ("notNull(Object x)", &[guard]),
                (
                    "notNull(Object x, String",
                    &[r#"Contract(value = "null, _ -> fail", pure = true)"#],
                ),
            ],
        )?;
    }
    query(
        &VALIDATE.replace("org.apache.commons.lang3", "tester"),
        "Validate",
        &[
            ("isTrue(", &[]),
            ("state(boolean", &[]),
            ("notNull(Object x)", &[param]),
        ],
    )
}

#[test]
fn delegation_treats_an_absent_receiver_separately_from_an_explicit_this() -> Result<()> {
    query(
        SHAPES,
        "Shapes",
        &[
            (
                "testDirect(",
                &[r#"Contract(value = " -> this", pure = true)"#],
            ),
            ("testForward(", &["Contract(pure = true)"]),
            ("testForwardStatic(", &[r#"Contract(mutates = "this")"#]),
            ("testForwardParam(", &[r#"Contract(mutates = "this")"#]),
        ],
    )
}

#[test]
fn passing_a_value_is_not_a_dereference_in_return_inference() -> Result<()> {
    query(
        SHAPES,
        "Shapes",
        &[("testRequire(", &[r#"Contract("_, _, _ -> param1")"#])],
    )?;
    query(
        VALIDATE,
        "Validate",
        &[(
            "testRequire(",
            &[r#"Contract(value = "_ -> param1", pure = true)"#],
        )],
    )
}

#[test]
fn collection_delegates_preserve_mutability_and_literal_contracts() -> Result<()> {
    let view = &["Contract(pure = true)", "NotNull", "UnmodifiableView"][..];
    let frozen = &["Contract(pure = true)", "NotNull", "Unmodifiable"][..];
    query(
        SHAPES,
        "Shapes",
        &[
            ("testView(", view),
            ("testViewList(", view),
            ("testSnapshot(", frozen),
            ("testEmpty(", frozen),
            (
                "testOf(",
                &[
                    r#"Contract(value = " -> new", pure = true)"#,
                    "NotNull",
                    "Unmodifiable",
                ],
            ),
            (
                "testMutable(",
                &[r#"Contract(value = "_ -> new", pure = true)"#, "NotNull"],
            ),
            ("testDelegate(", frozen),
            ("testMixed(", &[r#"Contract("_, _ -> !null")"#]),
            (
                "testMixedNew(",
                &[r#"Contract("_, true -> new")"#, "NotNull"],
            ),
            (
                "testMaybe(",
                &[
                    r#"Contract(value = "_, true -> null; _, false -> !null", pure = true)"#,
                    "UnmodifiableView",
                ],
            ),
            (
                "testOwn(",
                &[r#"Contract(value = "_ -> param1", pure = true)"#],
            ),
        ],
    )
}

const FLOW: &str = include_str!("../../fixtures/navigation/returns/guards/Flow.java");

#[test]
fn return_type_and_return_value_have_independent_mutability() -> Result<()> {
    let frozen = &["Contract(pure = true)", "NotNull", "Unmodifiable"][..];
    query(
        FLOW,
        "Flow",
        &[
            ("testString(", frozen),
            ("testPlain(", &["Contract(pure = true)", "NotNull"]),
            ("testStringSDK(", frozen),
            ("testNoElements(", frozen),
            (
                "testMany(",
                &[
                    r#"Contract(value = " -> new", pure = true)"#,
                    "NotNull",
                    "Unmodifiable",
                ],
            ),
            ("testBoth(", &["NotNull", "UnmodifiableView"]),
            ("testOther(", &[r#"Contract("_ -> !null")"#]),
            (
                "testViewLocal(",
                &["Contract(pure = true)", "NotNull", "UnmodifiableView"],
            ),
            ("testCopyLocal(", frozen),
            (
                "testCopyOrNew(",
                &[r#"Contract("_, true -> new")"#, "NotNull"],
            ),
            (
                "testNullable(",
                &[
                    r#"Contract(value = "true -> !null; false -> null", pure = true)"#,
                    "Unmodifiable",
                ],
            ),
        ],
    )
}

#[test]
fn local_initializer_side_effects_filter_only_dependent_contracts() -> Result<()> {
    let fresh = &[r#"Contract(" -> new")"#, "NotNull"][..];
    query(
        FLOW,
        "Flow",
        &[
            ("testSide(", &["NotNull"]),
            ("testNoSide(", fresh),
            ("testField(", &[r#"Contract(mutates = "this")"#, "NotNull"]),
            ("testAllocation(", fresh),
            ("testUnresolved(", &["NotNull"]),
            (
                "testMutated(",
                &[
                    r#"Contract(value = " -> new", mutates = "this")"#,
                    "NotNull",
                ],
            ),
            ("testInitBeforeIf(", &["NotNull"]),
            (
                "testInitAfterIf(",
                &[r#"Contract("false -> fail")"#, "NotNull"],
            ),
            ("testPure(", &[r#"Contract("_, _ -> new")"#, "NotNull"]),
            ("testImpure(", &["NotNull"]),
            ("testUnrelated(", &["NotNull"]),
        ],
    )?;
    query(
        SHAPES,
        "Shapes",
        &[
            (
                "testAfter(",
                &[r#"Contract("_ -> new")"#, "NotNull", "NotNull"],
            ),
            (
                "testAfterConst(",
                &[r#"Contract(value = "_ -> new", pure = true)"#, "NotNull"],
            ),
            (
                "testAfterLocal(",
                &[r#"Contract(value = "_ -> new", pure = true)"#, "NotNull"],
            ),
            (
                "testConditional(",
                &[r#"Contract("_, _ -> new")"#, "NotNull"],
            ),
            (
                "testAfterCall(",
                &[r#"Contract("_ -> new")"#, "NotNull", "NotNull"],
            ),
        ],
    )
}

#[test]
fn anonymous_construction_visits_initializers_and_checks_the_base_constructor() -> Result<()> {
    let pure = &[r#"Contract(value = " -> new", pure = true)"#, "NotNull"][..];
    let list = &[r#"Contract(value = "_ -> new", pure = true)"#, "NotNull"][..];
    query(
        FLOW,
        "Flow",
        &[
            ("testRunnable(", pure),
            ("testInner(", pure),
            ("testInnerInit(", pure),
            (
                "testInnerBlock(",
                &[
                    r#"Contract(value = " -> new", mutates = "this")"#,
                    "NotNull",
                ],
            ),
            ("testAnonImplements(", pure),
            ("testAnonExtends(", pure),
            ("testArrayList(", pure),
            ("testAnonList(", list),
            ("testPlainList(", list),
        ],
    )?;
    query(
        SHAPES,
        "Shapes",
        &[("testRunnable(", pure), ("testObject(", pure)],
    )
}

#[test]
fn default_construction_checks_initializers_hierarchy_and_fresh_receivers() -> Result<()> {
    let pure = &[r#"Contract(value = " -> new", pure = true)"#, "NotNull"][..];
    let unknown = &[r#"Contract(" -> new")"#, "NotNull"][..];
    let writes = &[
        r#"Contract(value = " -> new", mutates = "this")"#,
        "NotNull",
    ][..];
    query(
        include_str!("../../fixtures/navigation/returns/guards/Creation.java"),
        "Creation",
        &[
            ("testInterface(", pure),
            ("testPlain(", pure),
            ("testPlainAnon(", pure),
            ("testLiteral(", pure),
            ("testComplex(", unknown),
            ("testInitial(", unknown),
            ("testHasConstructor(", unknown),
            ("testHasMethod(", pure),
            ("testImmutable(", pure),
            ("testStatic(", pure),
            ("testThread(", unknown),
            ("testTimer(", pure),
            ("testObject(", writes),
            ("testEmptyBlock(", pure),
            ("testAssignment(", writes),
            ("testAnonStatic(", unknown),
            ("testAnonField(", pure),
            ("testAnonCall(", unknown),
            ("testComparator(", pure),
            ("testUnresolved(", unknown),
            ("testStaticNew(", pure),
            ("testStaticData(", pure),
            ("testFreshLock(", unknown),
            ("testNewTimer(", unknown),
            ("testLambda(", &["Contract(pure = true)", "NotNull"]),
        ],
    )
}

#[test]
fn dereference_inference_distinguishes_enum_bounds_and_direct_calls() -> Result<()> {
    let identity = &[r#"Contract(value = "_ -> param1", pure = true)"#][..];
    query(
        include_str!("../../fixtures/navigation/returns/guards/Check.java"),
        "Check",
        &[
            ("testPlain(", identity),
            ("testMsg(", identity),
            ("testParam(", identity),
            ("testType(", identity),
            ("testEnum(", identity),
            ("testNone(", identity),
            ("testString(", identity),
            ("testLength(", &[identity[0], "NotNull", "NotNull"]),
            (
                "testDirect(",
                &[r#"Contract(value = "null -> fail; !null -> param1", pure = true)"#],
            ),
            (
                "testVoid(",
                &[r#"Contract(value = "null -> fail", pure = true)"#],
            ),
        ],
    )
}

#[test]
fn references_and_initializer_context_control_anonymous_method_inference() -> Result<()> {
    let source = include_str!("../../fixtures/navigation/returns/guards/Usage.java");
    let dir = sdk_project()?;
    let path = "src/tester/Usage.java";
    fs::create_dir_all(dir.path().join("src/tester"))?;
    fs::write(dir.path().join(path), source)?;
    let mut client = Client::new(dir.path(), &[])?;
    let pure = &["Contract(pure = true)"][..];
    let string = &["Contract(pure = true)", "NotNull"][..];
    let none = &[][..];
    let mut diffs = Vec::new();
    for (line, method, expected) in [
        (5, "testUnused", none),
        (6, "testStatic", pure),
        (7, "testByName", none),
        (8, "testByName", pure),
        (9, "testInternal", pure),
        (10, "testMethodRef", pure),
        (11, "testOtherCall", none),
        (15, "run", pure),
        (16, "testUnused2", none),
        (17, "toString", string),
        (20, "testNamed", string),
        (24, "testNamed", none),
        (28, "testNamed", string),
        (32, "testLocal", pure),
        (37, "testDirect", none),
        (40, "testVariable", pure),
    ] {
        let column = source.lines().nth(line - 1).unwrap().find(method).unwrap() + 1;
        let reply = client.call(
            line as i32 + 2,
            "get_symbol_info",
            json!({"filePath":path,"line":line,"column":column}),
        )?;
        assert_ne!(reply["isError"], true, "{reply}");
        let doc = reply["structuredContent"]["documentation"]
            .as_str()
            .unwrap();
        let actual = doc
            .split("_@")
            .skip(1)
            .filter_map(|s| s.split_once("_[").map(|r| r.0))
            .collect::<Vec<_>>();
        if actual != expected
            || doc.starts_with("[`tester.Usage")
            || !doc.contains(&format!("{method}("))
        {
            diffs.push(format!(
                "line {line} {method} {actual:?} expected {expected:?}, first line {:?}",
                doc.lines().next()
            ));
        }
    }
    assert!(diffs.is_empty(), "{}", diffs.join("\n"));
    Ok(())
}
