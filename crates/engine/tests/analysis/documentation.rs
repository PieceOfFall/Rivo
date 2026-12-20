//! Strict Java quick documentation, checked at both sides of each binding.
mod chains;
mod declarations;
mod inheritance;
mod markup;
mod sdk;
mod snippets;

use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

const API: &str = r#"package library;

/** Renders a label. */
public interface Labeler {
    /** Label the text.
     * @param text user input
     * @return the label
     */
    String label(String text);
}
"#;

const LABEL: &str = r#"package library;

public class Label implements Labeler {
    private static final String PREFIX = "ID: ";
    /** Format a label. */
    @Override
    public String label(String word) {
        return PREFIX + normalize(word);
    }
    private String normalize(String s) {
        return s.trim().toUpperCase(java.util.Locale.ROOT);
    }
    public static void main(String[] args) {
        Label item = new Label();
        System.out.println(item.label("one"));
    }
    private String maybe(String value) {
        return value == null ? null : value.trim();
    }
}
"#;

fn project() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    fs::create_dir(root.path().join(".idea"))?;
    fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_1_8" project-jdk-name="temurin8" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    fs::write(root.path().join("Label.java"), LABEL)?;
    fs::write(root.path().join("Labeler.java"), API)?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    Ok((root, engine))
}
async fn at(engine: &Arc<Engine>, line: usize, token: &str) -> Result<Value> {
    let l = LABEL.lines().nth(line - 1).unwrap();
    let index = l.find(token).unwrap();
    let col = l[..index].encode_utf16().count() + 1;
    engine
        .call(
            "get_symbol_info",
            json!({"filePath":"Label.java","line":line,"column":col}),
            Default::default(),
        )
        .await
}

#[tokio::test]
async fn declaration_and_reference_share_inherited_parameter_and_return_docs() -> Result<()> {
    let (_root, e) = project()?;
    let declaration = at(&e, 7, "label").await?;
    let usage = at(&e, 15, "label").await?;
    assert!(declaration.get("symbolInfo").is_none(), "{declaration}");
    assert_eq!(usage["symbolInfo"]["declarationLine"], 7);
    assert_eq!(usage["documentation"], declaration["documentation"]);
    let markdown = usage["documentation"].as_str().unwrap();
    assert!(
        markdown.contains("Format a label.") && markdown.contains("Specified by:"),
        "{markdown}"
    );
    let expected = if rivo_toolchain::jdk::java_home().is_some() {
        "library.Labeler#label(java.lang.String)"
    } else {
        "library.Labeler#label(String)"
    };
    assert!(markdown.contains(expected), "{markdown}");
    assert!(
        markdown.contains("word")
            && markdown.contains("user input")
            && markdown.contains("the label"),
        "{markdown}"
    );
    let parameter = at(&e, 8, "word").await?;
    assert_eq!(parameter["symbolInfo"]["name"], "word");
    assert!(
        parameter["documentation"]
            .as_str()
            .unwrap()
            .ends_with("word\u{60} – user input"),
        "{parameter}"
    );
    Ok(())
}

#[tokio::test]
async fn quick_docs_show_type_links_modifiers_values_and_package_members() -> Result<()> {
    let (root, e) = project()?;
    let title = at(&e, 3, "Label").await?;
    let doc = title["documentation"].as_str().unwrap();
    assert!(
        doc.contains("public class Label\nimplements [")
            && doc.contains("psi_element://library.Labeler"),
        "{doc}"
    );
    let pkg = at(&e, 1, "library").await?;
    let text = pkg["documentation"].as_str().unwrap();
    assert!(
        text.contains("Package classes:")
            && text.contains("psi_element://library.Label")
            && text.contains("psi_element://library.Labeler"),
        "{text}"
    );
    let field = at(&e, 8, "PREFIX").await?;
    let doc = field["documentation"].as_str().unwrap();
    assert!(
        doc.contains("private static final ") && doc.ends_with("PREFIX = \"ID: \""),
        "{doc}"
    );
    let local = at(&e, 15, "item").await?;
    let doc = local["documentation"].as_str().unwrap();
    assert!(
        doc.contains("item = new ") && doc.matches("psi_element://library.Label").count() == 2,
        "{doc}"
    );
    if rivo_toolchain::jdk::java_home().is_some() {
        let main = at(&e, 13, "main").await?;
        let doc = main["documentation"].as_str().unwrap();
        assert!(
            doc.contains("public static\u{a0}void\u{a0}main(")
                && doc.contains("psi_element://java.lang.String)[]\u{a0}args"),
            "{doc}"
        );
    }
    let native = Engine::new(
        &[root.path().into()],
        Config {
            enhanced: true,
            ..Config::default()
        },
    )?;
    assert_eq!(
        at(&native, 3, "Label").await?["symbolInfo"]["name"],
        "Label"
    );
    Ok(())
}

#[tokio::test]
async fn inferred_nullness_requires_proven_return_and_parameter_contracts() -> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (_root, e) = project()?;
    let strict = at(&e, 10, "normalize").await?;
    assert_eq!(
        strict["documentation"]
            .as_str()
            .unwrap()
            .matches("_@NotNull_")
            .count(),
        2,
        "{strict}"
    );
    let optional = at(&e, 17, "maybe").await?;
    assert!(
        !optional["documentation"]
            .as_str()
            .unwrap()
            .contains("_@NotNull_"),
        "{optional}"
    );
    Ok(())
}

#[tokio::test]
async fn package_hits_are_confined_to_the_name_after_the_keyword() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("A.java"), "package a;\nclass A {}")?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let at = |column| {
        engine.call(
            "get_symbol_info",
            json!({"filePath":"A.java","line":1,"column":column}),
            Default::default(),
        )
    };
    assert_eq!(at(2).await?, json!({"documentation":""}));
    assert!(
        at(9).await?["documentation"]
            .as_str()
            .unwrap()
            .contains("psi_element://a.A")
    );
    Ok(())
}

#[tokio::test]
async fn quick_docs_align_keywords_annotations_throws_editorconfig_and_type_params() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join(".editorconfig"),
        "root = true\n[*.{java, xml}]\nindent_size = 2\n",
    )?;
    fs::write(
        root.path().join("Doc.java"),
        r#"package demo;
import java.lang.annotation.Documented;
@Documented
@interface Tag { String value(); }
/**
 * Summary with <code>code</code> and {@link Doc}.
 * @author Alice
 * @author Bob
 */
@Tag("v1")
public class Doc<E> {
    /**
     * Load item.
     * @param <T> element type
     * @param key lookup key
     * @return loaded item
     */
    @Override
    @Tag("m1")
    public <T> T load(String key) throws Exception { return null; }
}
"#,
    )?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    // Cursor on `class` keyword resolves to Doc without symbolInfo.
    let kw = engine
        .call(
            "get_symbol_info",
            json!({"filePath":"Doc.java","line":11,"column":8}),
            Default::default(),
        )
        .await?;
    assert!(kw.get("symbolInfo").is_none(), "{kw}");
    let kw_doc = kw["documentation"].as_str().unwrap();
    assert!(
        kw_doc.contains("psi_element://demo.Tag)(\"v1\")"),
        "{kw_doc}"
    );
    assert!(
        kw_doc.contains("Summary with `code` and [`Doc`](psi_element://demo.Doc)"),
        "{kw_doc}"
    );
    assert!(
        kw_doc.contains("| \nAuthor:\n | \nAlice, Bob\n |"),
        "{kw_doc}"
    );
    // Cursor inside Javadoc comment resolves to owning declaration.
    let inside_doc = engine
        .call(
            "get_symbol_info",
            json!({"filePath":"Doc.java","line":6,"column":10}),
            Default::default(),
        )
        .await?;
    assert_eq!(inside_doc["documentation"], kw["documentation"]);
    // Method doc: owner `<E>`, `@Tag` shown, `@Override` hidden, `<T>`, 2-space indent, `throws`, `Type parameters:`, `Throws:`.
    let method = engine
        .call(
            "get_symbol_info",
            json!({"filePath":"Doc.java","line":20,"column":18}),
            Default::default(),
        )
        .await?;
    let mdoc = method["documentation"].as_str().unwrap();
    assert!(
        mdoc.contains("[`demo.Doc<E>`](psi_element://demo.Doc)"),
        "{mdoc}"
    );
    assert!(mdoc.contains("psi_element://demo.Tag)(\"m1\")"), "{mdoc}");
    assert!(!mdoc.contains("@Override"), "{mdoc}");
    assert!(
        mdoc.contains("public\u{a0}<T>\u{a0}T\u{a0}load(\n  "),
        "{mdoc}"
    );
    assert!(mdoc.contains("\nthrows\u{a0}"), "{mdoc}");
    assert!(
        mdoc.contains("| \nType parameters:\n | `<T>` – element type |"),
        "{mdoc}"
    );
    assert!(mdoc.contains("| \nThrows:\n |"), "{mdoc}");
    Ok(())
}

#[tokio::test]
async fn class_literal_binds_generic_type_parameter_for_incoming_calls() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Api.java"),
        r#"package demo;
class Pageable {}
class Matchers {
    static <T> T any(Class<T> type) { return null; }
    static <T> T eq(T value) { return value; }
}
interface Repo {
    void find(String name, Pageable page);
}
class RepoTest {
    Repo repo;
    void test() {
        repo.find(Matchers.eq("a"), Matchers.any(Pageable.class));
    }
}
"#,
    )?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let calls = engine
        .call(
            "analyze_calls",
            json!({"symbolFqn":"demo.Repo.find","analysisKind":"INCOMING_CALLS","depth":2}),
            Default::default(),
        )
        .await?;
    let tree = calls.as_str().unwrap_or_default();
    assert!(tree.contains("test()"), "{calls}");
    Ok(())
}

#[tokio::test]
async fn quick_docs_infer_contracts_not_null_params_br_empty_return_and_jdk_supers() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::create_dir(root.path().join(".idea"))?;
    fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17" project-jdk-name="jdk17" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    fs::write(
        root.path().join("Sample.java"),
        r#"package demo;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;

public class Sample implements InvocationHandler {
    /**
     * Line one<br>
     * Line two<br>
     *
     * @return
     */
    public static Sample create() {
        return create("ok");
    }

    public static Sample create(String label) {
        return new Sample();
    }

    public static Sample maybeCreate(Object input) {
        if (input == null) {
            return null;
        }
        return new Sample();
    }

    public String describe(Object target, String extra) {
        String s = target.toString();
        if (s.isEmpty()) {
            return extra;
        }
        return s;
    }

    @Override
    public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
        return null;
    }
}
"#,
    )?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let call_doc = |line, col| {
        engine.call(
            "get_symbol_info",
            json!({"filePath":"Sample.java","line":line,"column":col}),
            Default::default(),
        )
    };
    let create = call_doc(12, 26).await?;
    let cdoc = create["documentation"].as_str().unwrap();
    assert_eq!(cdoc.matches("_@Contract(").count(), 1, "{cdoc}");
    assert!(
        cdoc.contains("_@Contract(value = \" -> new\",\u{a0}pure = true)_"),
        "{cdoc}"
    );
    assert!(cdoc.contains("_@NotNull_"), "{cdoc}");
    assert!(cdoc.contains("Line one\nLine two"), "{cdoc}");
    assert!(!cdoc.contains("Line one\n\nLine two"), "{cdoc}");
    assert!(cdoc.contains("| \nReturns:\n | \n |"), "{cdoc}");

    let maybe = call_doc(20, 26).await?;
    let mdoc = maybe["documentation"].as_str().unwrap();
    assert_eq!(mdoc.matches("_@Contract(").count(), 1, "{mdoc}");
    assert!(
        mdoc.contains("_@Contract(value = \"null -> null; !null -> new\",\u{a0}pure = true)_"),
        "{mdoc}"
    );
    assert!(!mdoc.contains("_@NotNull_"), "{mdoc}");

    let desc = call_doc(27, 19).await?;
    let ddoc = desc["documentation"].as_str().unwrap();
    assert_eq!(ddoc.matches("_@NotNull_").count(), 1, "{ddoc}");

    if rivo_toolchain::jdk::java_home().is_some() {
        let inv = call_doc(36, 19).await?;
        let idoc = inv["documentation"].as_str().unwrap();
        assert!(idoc.contains("Specified by:"), "{idoc}");
        assert!(
            idoc.contains("java.lang.reflect.InvocationHandler#invoke(java.lang.Object, java.lang.reflect.Method, java.lang.Object[])"),
            "{idoc}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn quick_docs_infer_purity_guarded_return_field_doc_and_unresolved_links() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Purity.java"),
        r#"package demo;
import java.util.Collection;

public final class Purity {
    /**
     * Error detail referencing {@link MissingType#getDetail()}.
     *
     * Plain blank line ignored.
     */
    private String detail;

    public String getDetail() {
        return detail;
    }

    public static <T extends CharSequence> T findMatch(Collection<T> items, int len) {
        for (T item : items) {
            if (item.length() == len) {
                return item;
            }
        }
        throw new IllegalArgumentException();
    }
}
"#,
    )?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let call_doc = |line, column| {
        engine.call(
            "get_symbol_info",
            json!({"filePath":"Purity.java","line":line,"column":column}),
            Default::default(),
        )
    };

    let getter = call_doc(12, 19).await?;
    let gdoc = getter["documentation"].as_str().unwrap();
    assert!(gdoc.contains("_@Contract(pure = true)_"), "{gdoc}");
    assert!(gdoc.contains("From field:"), "{gdoc}");
    assert!(gdoc.contains("MissingType.getDetail()"), "{gdoc}");
    assert!(!gdoc.contains("`MissingType.getDetail()`"), "{gdoc}");
    assert!(
        gdoc.contains("MissingType.getDetail(). Plain blank line ignored."),
        "{gdoc}"
    );

    let finder = call_doc(16, 46).await?;
    let fdoc = finder["documentation"].as_str().unwrap();
    // Both return type (dereferenced `item.length()` in enclosing `if`) and `items` param are `@NotNull`.
    assert_eq!(fdoc.matches("_@NotNull_").count(), 2, "{fdoc}");
    Ok(())
}

#[tokio::test]
async fn round8_quick_docs_align_pre_anchors_see_nested_erasure_object_overrides_and_contracts()
-> Result<()> {
    let root = tempfile::tempdir()?;
    fs::create_dir(root.path().join(".idea"))?;
    fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17" project-jdk-name="jdk17" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    fs::write(
        root.path().join("Round8Doc.java"),
        r#"package demo;
import java.util.Objects;
import java.util.stream.IntStream;

interface Computable<I, O> {
    O compute(I input);
}

public class Round8Doc<T extends Comparable<T>> implements Computable<T, String> {
    private final Object value = new Object() {
        public final void ping() {}
    };

    public static final class Inner {
        /**
         * Delegates to {@link #close()} with {@link T}.
         * @see Inner#build(String)
         * @see Round8Doc#close() custom label
         */
        public Inner build(String name) {
            return this;
        }
    }

    /**
     * Example:
     * <pre>
     *   a   = 1
     *   b   = 2
     * </pre>
     * Similar to <a
     * href="https://example.org/docs"> Example Docs</a>.
     *
     * @deprecated Use {@link #buildStream(int[])} instead.
     */
    @Deprecated
    public void close() {}

    @Override
    public String compute(T input) {
        return String.valueOf(input);
    }

    @Override
    public boolean equals(Object obj) {
        return this == obj;
    }

    public static <E extends Enum<E>> Class<E> asEnum(Class<E> enumClass) {
        Objects.requireNonNull(enumClass, "enumClass");
        return enumClass;
    }

    public static void checkNotNull(Object target) {
        Objects.requireNonNull(target, "target");
    }

    public static IntStream buildStream(final int... values) {
        return values == null ? IntStream.empty() : IntStream.of(values);
    }
}
"#,
    )?;
    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let call_doc = |line, column| {
        engine.call(
            "get_symbol_info",
            json!({"filePath":"Round8Doc.java","line":line,"column":column}),
            Default::default(),
        )
    };

    // 1. IU-263.8311.190 disables inference for the unreferenced
    // anonymous member. The complete response has no owner or annotation.
    let anon = call_doc(11, 27).await?;
    let adoc = anon["documentation"].as_str().unwrap();
    assert!(!adoc.starts_with("[`demo.Round8Doc"), "{adoc}");
    assert_eq!(adoc, "public final\u{a0}void\u{a0}ping()");

    // 2. Inner class doc: enclosing `#close()`, `@see` joined with `,\n`, nested `Round8Doc.Inner` link.
    let inner = call_doc(20, 22).await?;
    let idoc = inner["documentation"].as_str().unwrap();
    assert!(
        idoc.contains("psi_element://demo.Round8Doc#close()"),
        "{idoc}"
    );
    assert!(idoc.contains("Round8Doc.Inner"), "{idoc}");
    assert!(idoc.contains("[`T`](psi_element://T)"), "{idoc}");
    assert!(
        idoc.contains("[custom label](psi_element://demo.Round8Doc#close())"),
        "{idoc}"
    );
    assert!(idoc.contains("),\n["), "{idoc}");
    if rivo_toolchain::jdk::java_home().is_some() {
        assert!(
            idoc.contains("psi_element://demo.Round8Doc.Inner#build(java.lang.String)"),
            "{idoc}"
        );
    }

    // 3. Bounded generic owner header, `<pre>` spacing + trailing `\n `, multiline `<a href>`, `Deprecated` without `:`.
    let close = call_doc(37, 17).await?;
    let cdoc = close["documentation"].as_str().unwrap();
    assert!(cdoc.starts_with("[`demo.Round8Doc<T extends ["), "{cdoc}");
    assert!(cdoc.contains("   a   = 1\n   b   = 2"), "{cdoc}");
    assert!(
        cdoc.contains("[Example Docs](https://example.org/docs)"),
        "{cdoc}"
    );
    assert!(cdoc.contains("| \nDeprecated\n |"), "{cdoc}");
    assert!(!cdoc.contains("Deprecated:"), "{cdoc}");

    // 4. Erased type parameter in `Specified by:` URL (`#compute(java.lang.Object)`).
    let comp = call_doc(40, 19).await?;
    let comp_doc = comp["documentation"].as_str().unwrap();
    assert!(
        comp_doc.contains("psi_element://demo.Computable#compute(java.lang.Object)"),
        "{comp_doc}"
    );

    // 5. `equals(Object)`: contract `null -> false`, `pure = true`, and implicit `Overrides: equals in class Object`.
    let eq = call_doc(45, 20).await?;
    let eq_doc = eq["documentation"].as_str().unwrap();
    assert!(
        eq_doc.contains("_@Contract(value = \"null -> false\",\u{a0}pure = true)_"),
        "{eq_doc}"
    );
    if rivo_toolchain::jdk::java_home().is_some() {
        assert!(
            eq_doc.contains("psi_element://java.lang.Object#equals(java.lang.Object)"),
            "{eq_doc}"
        );
    }

    // 6. Both direct captures return only the identity contract. Passing
    // enumClass as an argument does not dereference the parameter.
    let as_enum = call_doc(49, 48).await?;
    let ae_doc = as_enum["documentation"].as_str().unwrap();
    assert_eq!(ae_doc.matches("_@NotNull_").count(), 0, "{ae_doc}");
    assert_eq!(ae_doc.matches("_@").count(), 1, "{ae_doc}");
    assert!(
        ae_doc.contains("_@Contract(value = \"_ -> param1\",\u{a0}pure = true)_"),
        "{ae_doc}"
    );

    // 7. Single-statement `Objects.requireNonNull(target, ...)` in void method -> `null -> fail, pure = true`.
    let check = call_doc(54, 24).await?;
    let chk_doc = check["documentation"].as_str().unwrap();
    assert!(
        chk_doc.contains("_@Contract(value = \"null -> fail\",\u{a0}pure = true)_"),
        "{chk_doc}"
    );

    // 8. Complementary ternary branches collapse to `_@Contract("_ -> !null")_`.
    let stream = call_doc(58, 29).await?;
    let st_doc = stream["documentation"].as_str().unwrap();
    assert!(st_doc.contains("_@Contract(\"_ -> !null\")_"), "{st_doc}");

    Ok(())
}
