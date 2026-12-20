//! The signature cache must see exactly the same source declaration model as
//! project parsing, including local IDs used by nested and anonymous types.
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Lang, parse_library, parse_project};

#[test]
fn library_units_equal_a_project_parse_with_usage_data_removed() -> Result<()> {
    let budget = Budget::seconds(10);
    let java = r#"package demo;
import java.util.function.Function;
public final class Box<T extends Number> {
    final Object a = new Object() { int value; }, b = new Object();
    private String value;
    public Box() { this(null); }
    public Box(String input) { value = input; }
    public String getValue() { return value; }
    public final String absent() { return null; }
    /** Nested declarations keep their source locations. */
    public <P> void run(@Deprecated P... args) throws ReflectiveOperationException {
        class Inner { void work() {} }
        Runnable ref = new Inner()::work;
        Function<String, String> f = (String text) -> text.trim();
        Class.forName("demo.Box").getDeclaredMethod("run", Object[].class);
        ref.run();
        String \u0061lias = f.apply(value);
    }
}"#;
    let kotlin = r#"package demo
class Source(private val name: String) {
    fun run(items: List<String>) = items.map { it.trim() + name }
}"#;
    let large = format!(
        "class Many {{ {} }}",
        (0..400)
            .map(|i| format!("/** @return field {i} */ int read{i}() {{ return key({i}); }}\n"))
            .collect::<String>()
    );
    for (lang, source) in [
        (Lang::Java, java),
        (Lang::Kotlin, kotlin),
        (Lang::Java, large.as_str()),
        (Lang::Java, "class Broken { void run() { missing( ; } }"),
    ] {
        let mut reference = parse_project(lang, source, &budget)?;
        if source == java {
            assert!(reference.diagnostics.is_empty());
            assert!(!reference.refs.is_empty());
        }
        reference.discard_references();
        assert!(reference.java_fragments.is_empty());
        let actual = parse_library(lang, source, &budget)?;
        assert!(actual.refs.is_empty());
        assert!(actual.java_fragments.is_empty());
        assert_eq!(
            postcard::to_allocvec(&actual)?,
            postcard::to_allocvec(&reference)?
        );
    }
    Ok(())
}
