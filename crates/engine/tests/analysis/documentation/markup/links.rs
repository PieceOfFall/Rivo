//! JavaDocUtil distinguishes the user-visible label, the declared
//! navigation target and the signature used to select a method.
use super::{Result, fs, named, setup, view};

const LINKS: &str = include_str!("../../../../../../tests/fixtures/navigation/javadoc/Links.java");

#[tokio::test]
async fn direct_super_substitution_is_separate_from_erased_target_types() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Links.java"), LINKS)?;
    for (name, expected) in [
        (
            "showDirect",
            r##"[`hidden(String)`](psi_element://check.Concrete#hidden(java.lang.String)) hidden(Object) [`upper(String)`](psi_element://check.Upper#upper(java.lang.Object)) upper(Object) upper()"##,
        ),
        (
            "showGenerics",
            r##"upper(String) [`upper(Object)`](psi_element://check.Upper#upper(java.lang.Object)) [`mid(Long)`](psi_element://check.Middle#mid(java.lang.Object)) mid(Object) [`mid`](psi_element://check.Middle#mid(java.lang.Object))"##,
        ),
        (
            "showVarargs",
            r##"[`array(String...)`](psi_element://check.Links#array(java.lang.String[])) [`array(String[])`](psi_element://check.Links#array(java.lang.String[])) [`build(Number[])`](psi_element://check.Links#build(java.lang.Number[])) build(Object[]) [`num`](psi_element://check.Links#num(java.lang.Number[])) [`many`](psi_element://check.Links#many(java.util.List[]))"##,
        ),
        (
            "showSelf",
            r##"[`Links`](psi_element://check.Links#Links()) [`Links()`](psi_element://check.Links#Links()) [`Links(String name)`](psi_element://check.Links#Links(java.lang.String)) Links.Links(int) Links.none() [`title`](psi_element://check.Links#title) [`toString()`](psi_element://java.lang.Object#toString())"##,
        ),
        (
            "showType",
            r##"[`T`](psi_element://T) [`num(T...)`](psi_element://check.Links#num(java.lang.Number[])) [`num(Number[])`](psi_element://check.Links#num(java.lang.Number[])) [`num(Number...)`](psi_element://check.Links#num(java.lang.Number[])) num(Object[]) [`num(java.lang.Number...)`](psi_element://check.Links#num(java.lang.Number[]))"##,
        ),
    ] {
        let doc = named(&engine, "Links", LINKS, name).await?;
        assert_eq!(
            doc.rsplit_once('\n').map_or(doc.as_str(), |(_, body)| body),
            expected,
            "{name}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn type_arguments_and_qualifiers_follow_doc_reference_syntax() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Links.java"), LINKS)?;
    for (name, expected) in [
        (
            "showRaw",
            r##"[`call(List, Map)`](psi_element://check.Links#call(java.util.List, java.util.Map)) call(List,Map) [`call(List, Map)`](psi_element://check.Links#call(java.util.List, java.util.Map)) [`any(List)`](psi_element://check.Links#any(java.util.List)) any(List) [`any(List)`](psi_element://check.Links#any(java.util.List))"##,
        ),
        (
            "showNested",
            r##"Inner Links.Inner [`Links.Inner`](psi_element://check.Links.Inner) [`take(Links.Inner)`](psi_element://check.Links#take(check.Links.Inner)) [`take(Links.Inner)`](psi_element://check.Links#take(check.Links.Inner)) [`take(Links.Inner)`](psi_element://check.Links#take(check.Links.Inner)) [`Map.Entry`](psi_element://java.util.Map.Entry) [`Map.Entry`](psi_element://java.util.Map.Entry) [`takeMap(Map.Entry)`](psi_element://check.Links#takeMap(java.util.Map.Entry))"##,
        ),
        (
            "showMissing",
            r##"See [`java.util`](psi_element://java.util) [`String`](psi_element://java.lang.String) bad Unresolved.x String.nope(Object) missing(java.lang.String) abc."##,
        ),
        (
            "showArguments",
            r##"[`Map.put(Object key, Object value)`](psi_element://java.util.Map#put(java.lang.Object, java.lang.Object)) [`Map.get(Object o)`](psi_element://java.util.Map#get(java.lang.Object)) [`call(List list, Map map)`](psi_element://check.Links#call(java.util.List, java.util.Map)) [`take(Links.Inner key)`](psi_element://check.Links#take(check.Links.Inner))"##,
        ),
        (
            "showTyped",
            r##"[`List`](psi_element://java.util.List) [`#get(int)`](psi_element://java.util.List) [`ArrayList.stream()`](psi_element://java.util.Collection#stream()) [`Collections.emptyList`](psi_element://java.util.Collections#emptyList()) [`ArrayList.get(int)`](psi_element://java.util.ArrayList#get(int))"##,
        ),
        (
            "showLabels",
            r##"[`custom **label**`](psi_element://check.Links#array(java.lang.String[])) [**plain**](psi_element://java.lang.String) [`abc xyz`](psi_element://java.lang.String) [`<x>`](psi_element://java.lang.String)"##,
        ),
    ] {
        let doc = named(&engine, "Links", LINKS, name).await?;
        assert_eq!(
            doc.rsplit_once('\n').map_or(doc.as_str(), |(_, body)| body),
            expected,
            "{name}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn compiled_declaration_order_and_parameter_spelling_are_preserved() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Links.java"), LINKS)?;
    for (name, expected) in [(
        "showPlatform",
        r##"[`String.valueOf`](psi_element://java.lang.String#valueOf(java.lang.Object)) [`String.copyValueOf`](psi_element://java.lang.String#copyValueOf(char[], int, int)) [`String.format(String, Object[])`](psi_element://java.lang.String#format(java.lang.String, java.lang.Object...)) [`String.format`](psi_element://java.lang.String#format(java.lang.String, java.lang.Object...)) String.notThere"##,
    )] {
        let doc = named(&engine, "Links", LINKS, name).await?;
        assert_eq!(
            doc.rsplit_once('\n').map_or(doc.as_str(), |(_, body)| body),
            expected,
            "{name}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn value_tags_evaluate_initializers_and_preserve_unresolved_references() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (root, engine) = setup()?;
    fs::write(root.path().join("src/check/Links.java"), LINKS)?;
    for (name, expected) in [
        (
            "showValue",
            r##"["app"](psi_element://check.Links#APP) [9](psi_element://check.Links#SIZE) [a](psi_element://check.Links#CH) [true](psi_element://check.Links#OK) ["app-9"](psi_element://check.Links#Build) ["Title"](psi_element://check.Links#title) [4](psi_element://check.Links#change) {@value #missing} {@value}"##,
        ),
        (
            "showConst",
            r##"[2147483647](psi_element://java.lang.Integer#MAX_VALUE) [3.141592653589793](psi_element://java.lang.Math#PI) {@value java.lang.Boolean#TRUE} {@value String#CASE_INSENSITIVE_ORDER}"##,
        ),
    ] {
        let doc = named(&engine, "Links", LINKS, name).await?;
        assert_eq!(
            doc.rsplit_once('\n').map_or(doc.as_str(), |(_, body)| body),
            expected,
            "{name}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn field_precedence_implicit_constructors_and_inherited_members() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (_root, engine) = setup()?;
    for (name, expected) in [
        (
            "showSimple",
            r##"[`both`](psi_element://check.View#both) [`both()`](psi_element://check.View#both()) Nested [`View.Nested`](psi_element://check.View.Nested) [`.View()`](psi_element://check.View) missing"##,
        ),
        (
            "showList",
            r##"[`ArrayList.stream()`](psi_element://java.util.Collection#stream()) [`ArrayList.size`](psi_element://java.util.ArrayList#size) [`List.add(Object)`](psi_element://java.util.List#add(java.lang.Object)) [`List.get`](psi_element://java.util.List#get(int)) List.EMPTY"##,
        ),
    ] {
        assert_eq!(view(&engine, name).await?, expected, "{name}");
    }
    Ok(())
}

#[tokio::test]
async fn value_tags_link_only_to_actual_field_initializers() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (_root, engine) = setup()?;
    for (name, expected) in [(
        "showValues",
        r##"["X"](psi_element://check.View#VERSION) [3](psi_element://check.View#FLAG) {@value #both}"##,
    )] {
        assert_eq!(view(&engine, name).await?, expected, "{name}");
    }
    Ok(())
}

#[tokio::test]
async fn value_tags_evaluate_the_initializer_and_link_only_to_other_fields() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (root, engine) = setup()?;
    const VALUES: &str =
        include_str!("../../../../../../tests/fixtures/navigation/javadoc/Values.java");
    fs::write(root.path().join("src/check/Values.java"), VALUES)?;
    fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_21" project-jdk-name="temurin21" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    for (method, expected) in [
        (
            "showNumbers",
            r##"[31](psi_element://check.Values#FLAG) [31](psi_element://check.Values#FLAG) [31](psi_element://check.Values#FLAG) [5](psi_element://check.Values#changing) {@value #x} [34](psi_element://check.Values#y) [248](psi_element://check.Values#z)"##,
        ),
        (
            "showPrimitives",
            r##"["Abc"<b> & Π"](psi_element://check.Values#word) [a](psi_element://check.Values#ch) [6.0](psi_element://check.Values#real) [3.14](psi_element://check.Values#special) [12](psi_element://check.Values#wide) [true](psi_element://check.Values#yes) [42](psi_element://check.Values#boxed)"##,
        ),
        (
            "showStrings",
            r##"["word 31"](psi_element://check.Values#other) {@value #run} ["Abc"<b> & Π-34"](psi_element://check.Values#compound) {@value #notHere}"##,
        ),
        (
            "showFormatted",
            r##"[0031](psi_element://check.Values#FLAG) [1f](psi_element://check.Values#FLAG) [word 31](psi_element://check.Values#other) {@value "%.1f" #real}"##,
        ),
        (
            "showPlatform",
            r##"[-128](psi_element://java.lang.Byte#MIN_VALUE) [-2147483648](psi_element://java.lang.Integer#MIN_VALUE) [9223372036854775807](psi_element://java.lang.Long#MAX_VALUE) [NaN](psi_element://java.lang.Double#NaN) [￿](psi_element://java.lang.Character#MAX_VALUE)"##,
        ),
    ] {
        assert_eq!(
            named(&engine, "Values", VALUES, method).await?,
            expected,
            "{method}"
        );
    }
    let field = engine
        .call(
            "get_symbol_info",
            serde_json::json!({"filePath":"src/check/Values.java","line":4,"column":29}),
            Default::default(),
        )
        .await?;
    assert!(
        field["documentation"]
            .as_str()
            .unwrap()
            .ends_with("Here 31 and 31 or 31"),
        "{field}"
    );
    Ok(())
}
