//! Java 8 syntax, receiver binding and suppression through the public engine.
use super::{Result, Value, findings, workspace};

async fn inspect(text: &str, rule: &str) -> Result<Vec<Value>> {
    let (_root, engine) = workspace(&[("Style.java", text)])?;
    let diagnostics = findings(&engine, "Style", "warning").await?;
    Ok(diagnostics
        .into_iter()
        .filter(|d| d["inspectionId"] == rule)
        .collect())
}

#[tokio::test]
async fn synchronization_reports_local_bindings_but_not_fields_or_suppressed_locks() -> Result<()> {
    let source = r#"package tester;
public class Style {
    static final Object MUTEX = new Object();
    Object a;
    void lock(Object a){
        synchronized (a) { }
        synchronized ((a)) { }
        Object b = new Object();
        synchronized (b) { }
        synchronized (this.a) { }
        synchronized (MUTEX) { }
        final Object shared = MUTEX;
        synchronized(shared) { }
        //noinspection SynchronizationOnLocalVariableOrMethodParameter
        synchronized (b) { }
    }
    @SuppressWarnings("SynchronizationOnLocalVariableOrMethodParameter")
    void skip(Object a) { synchronized(a) {} }
}"#;
    let rows = inspect(source, "SynchronizationOnLocalVariableOrMethodParameter").await?;
    assert_eq!(rows.len(), 3, "{rows:?}");
    for (item, (line, column, message)) in rows.iter().zip([
        (6, 23, "Synchronization on method parameter 'a'"),
        (7, 24, "Synchronization on method parameter 'a'"),
        (9, 23, "Synchronization on local variable 'b'"),
    ]) {
        assert_eq!(item["line"], line);
        assert_eq!(item["column"], column);
        assert_eq!(item["severity"], "WARNING");
        assert_eq!(item["description"], message);
    }
    Ok(())
}

#[tokio::test]
async fn trailing_brackets_are_distinguished_from_standard_array_types_and_element_access()
-> Result<()> {
    let text = r#"package tester;
public class Style {
    int items[];
    int read()[] {return items;}
    int run(String args[], int[] prefix) {
        int first[] = {1}, second[] = {2};
        for (String row[] : new String[][]{args}) return row.length;
        //noinspection CStyleArrayDeclaration
        int hidden[] = {1};
        return prefix.length + first[0] + second[0] + hidden[0];
    }
}"#;
    let rows = inspect(text, "CStyleArrayDeclaration").await?;
    let expected = [
        "Field 'items' has C-style array type declaration",
        "Method 'read()' has C-style array return type declaration",
        "Parameter 'args' has C-style array type declaration",
        "Local variable 'first' has C-style array type declaration",
        "Local variable 'second' has C-style array type declaration",
        "Parameter 'row' has C-style array type declaration",
    ];
    assert_eq!(rows.len(), expected.len(), "{rows:?}");
    for (item, message) in rows.iter().zip(expected) {
        assert_eq!(item["description"], message);
        assert_eq!(item["severity"], "WARNING");
    }
    Ok(())
}

#[tokio::test]
async fn non_ascii_identifiers_report_the_first_non_ascii_character_not_literals_or_comments()
-> Result<()> {
    let source = r#"package tester;
public class Style {
    int total额;
    int run(int 数量) {
        // 中文 comments must remain valid
        String message = "中文";
        return 数量 + total额 + message.length();
    }
}"#;
    let rows = inspect(source, "NonAsciiCharacters").await?;
    assert_eq!(rows.len(), 6, "{rows:?}");
    let at = rows
        .iter()
        .map(|v| (v["line"].as_u64().unwrap(), v["column"].as_u64().unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(at, [(3, 14), (3, 14), (4, 17), (7, 16), (7, 26), (7, 26)]);
    assert_eq!(rows[0]["description"], "Non-ASCII characters");
    assert_eq!(rows[1]["description"], "Non-ASCII symbols in ASCII word");
    Ok(())
}

#[tokio::test]
async fn suppression_comments_follow_one_statement_even_when_lines_are_shared_or_wrapped()
-> Result<()> {
    let source = r#"package tester;
public class Style {
    int count(int 参数){
        //noinspection NonAsciiCharacters
        int 值=参数; return 值;
    }
    int next(String[] args) {
        //noinspection NonAsciiCharacters
        int
           计数 = args.length;
        return 计数;
    }
    int same(String[] args){
        //noinspection NonAsciiCharacters
        int a宽b高 = args.length; return a宽b高;
    }
}"#;
    let rows = inspect(source, "NonAsciiCharacters").await?;
    assert_eq!(rows.len(), 7, "{rows:?}");
    let lines: Vec<_> = rows.iter().map(|r| r["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, [3, 5, 11, 15, 15, 15, 15]);
    assert!(rows[3]["column"].as_u64() < rows[5]["column"].as_u64());
    Ok(())
}

#[tokio::test]
async fn lock_scope_and_reassignment_change_the_sharing_decision() -> Result<()> {
    let source = r#"package tester;
public class Style {
    private static final Object MUTEX = new Object();
    Object get() {return MUTEX;}
    void lock(Object key) {
        Object a = MUTEX;
        synchronized (a) { }
        Object b = get();
        synchronized (b) { }
        Object c = MUTEX;
        c = key;
        synchronized (c) { }
        Runnable capture = () -> {synchronized(key){}};
        class Child { void use(){synchronized(key){}} }
        Runnable local = () -> { Object d=new Object();synchronized(d){} };
    }
}"#;
    let rows = inspect(source, "SynchronizationOnLocalVariableOrMethodParameter").await?;
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0]["line"], 12);
    assert_eq!(rows[1]["line"], 15);
    Ok(())
}

#[tokio::test]
async fn unicode_identifier_escapes_do_not_create_a_syntax_error_or_an_unused_alias() -> Result<()>
{
    let code = r#"package tester;
public class Style {
    public int run(int \u6570){
        int \u03c0=数;
        return π + \u03c0;
    }
    public static void main(String[] args){System.exit(new Style().run(args.length));}
}"#;
    let (_root, engine) = workspace(&[("Style.java", code)])?;
    let rows = findings(&engine, "Style", "warning").await?;
    assert!(
        !rows
            .iter()
            .any(|d| d["severity"] == "ERROR" || d["inspectionId"] == "unused"),
        "{rows:?}"
    );
    let escapes = rows
        .iter()
        .filter(|d| d["inspectionId"] == "UnnecessaryUnicodeEscape")
        .collect::<Vec<_>>();
    assert_eq!(escapes.len(), 3, "{rows:?}");
    assert_eq!(
        escapes[2]["description"],
        r"Unicode escape sequence '\u03c0' can be replaced with 'π'"
    );
    assert_eq!(escapes[2]["column"], 20);
    Ok(())
}

#[tokio::test]
async fn changing_the_project_profile_enables_promoted_checks_in_errors_only_queries() -> Result<()>
{
    let source = r#"package tester;
public class Style {
    public static void main(String[] args){
        if(args[0].length()==0)return;
        //noinspection SizeReplaceableByIsEmpty
        if(args[1].length()==0)return;
        int values[]={args.length};
        System.err.print(values[0]);
    }
}"#;
    let (root, engine) = workspace(&[("Style.java", source)])?;
    assert!(findings(&engine, "Style", "error").await?.is_empty());
    let dir = root.path().join(".idea/inspectionProfiles");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("Project_Default.xml"),
        r#"<profile>
        <inspection_tool class="SizeReplaceableByIsEmpty" level="ERROR" enabled="true"/>
        <inspection_tool class="CStyleArrayDeclaration" level="ERROR" enabled="false"/>
    </profile>"#,
    )?;
    let promoted = findings(&engine, "Style", "error").await?;
    assert_eq!(promoted.len(), 1, "{promoted:?}");
    assert_eq!(promoted[0]["inspectionId"], "SizeReplaceableByIsEmpty");
    assert_eq!(promoted[0]["severity"], "ERROR");
    assert_eq!(promoted[0]["line"], 4);
    std::fs::write(dir.join("Project_Default.xml"), "<profile/>")?;
    assert!(findings(&engine, "Style", "error").await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn modifiers_diamond_serial_javadoc_and_string_builder_append_match_idea() -> Result<()> {
    let iface = r#"package tester;
/** See https://example.com/spec for details. */
public interface Service {
    /**
     * Run job.
     * @return nothing
     */
    public void run();
}
"#;
    let impl_src = r#"package tester;
import java.io.Serializable;
import java.util.*;

public class ServiceImpl implements Service, Serializable {
    private static final long serialVersionUID = 1L;
    private String prefix = "ok";

    /**
     * @return
     */
    public static final Set<String> makeSet(String a) {
        List<String> list = new ArrayList<String>();
        StringBuilder sb = new StringBuilder();
        sb.append("v=" + a);
        list.add(sb.toString());
        return new HashSet<String>(list);
    }

    @Override
    public void run() {
        Object raw = prefix;
        String s = (String) raw;
        System.out.println(makeSet(s));
    }
}
"#;
    let (root, _engine) = workspace(&[("Service.java", iface), ("ServiceImpl.java", impl_src)])?;
    std::fs::create_dir_all(root.path().join(".idea"))?;
    std::fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17" project-jdk-name="jdk17" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    let engine = rivo_engine::Engine::new(&[root.path().into()], rivo_engine::Config::default())?;
    let iface_rows = findings(&engine, "Service", "warning").await?;
    assert!(
        iface_rows
            .iter()
            .any(|d| d["inspectionId"] == "JavadocLinkAsPlainText"
                && d["description"] == "Link specified as plain text"),
        "{iface_rows:?}"
    );
    assert!(
        iface_rows
            .iter()
            .any(|d| d["inspectionId"] == "JavadocDeclaration"
                && d["description"] == "Tag 'return' is not allowed here"),
        "{iface_rows:?}"
    );
    assert!(
        iface_rows
            .iter()
            .any(|d| d["inspectionId"] == "UnnecessaryModifier"
                && d["description"] == "Modifier 'public' is redundant for interface members"),
        "{iface_rows:?}"
    );

    let impl_rows = findings(&engine, "ServiceImpl", "warning").await?;
    assert!(
        impl_rows
            .iter()
            .any(|d| d["inspectionId"] == "MissingSerialAnnotation"
                && d["description"]
                    == "'serialVersionUID' can be annotated with '@Serial' annotation"),
        "{impl_rows:?}"
    );
    assert!(
        impl_rows
            .iter()
            .any(|d| d["inspectionId"] == "FieldMayBeFinal"
                && d["description"] == "Field 'prefix' may be 'final'"),
        "{impl_rows:?}"
    );
    assert!(
        impl_rows
            .iter()
            .any(|d| d["inspectionId"] == "JavadocDeclaration"
                && d["description"] == "'@return' tag description is missing"),
        "{impl_rows:?}"
    );
    assert!(
        impl_rows
            .iter()
            .any(|d| d["inspectionId"] == "FinalStaticMethod"
                && d["description"] == "'static' method declared 'final'"),
        "{impl_rows:?}"
    );
    assert_eq!(
        impl_rows
            .iter()
            .filter(|d| d["inspectionId"] == "Convert2Diamond")
            .count(),
        2,
        "{impl_rows:?}"
    );
    assert!(
        impl_rows.iter().any(|d| d["inspectionId"]
            == "StringConcatenationInsideStringBufferAppend"
            && d["description"]
                == "String concatenation as argument to 'StringBuilder.append()' call"),
        "{impl_rows:?}"
    );
    // Narrowing cast local (`String s = (String) raw;`) must NOT be flagged as redundant.
    assert!(
        !impl_rows
            .iter()
            .any(|d| d["description"] == "Local variable 's' is redundant"),
        "{impl_rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn round3_core_java_inspections_match_idea() -> Result<()> {
    let anno = r#"package tester;
public @interface Limit {
    int min() default 0;
    int max() default 100;
}
"#;
    let marked = r#"package tester;
import org.jspecify.annotations.NullMarked;

@NullMarked
public interface Contract {
    String render(String input, String locale);
}
"#;
    let jspecify = r#"package org.jspecify.annotations;
public @interface NullMarked {}
"#;
    let sample = r#"package tester;
import java.util.Collection;

public class Sample implements Contract {
    @Limit(min = 0, max = 30)
    public String banner() {
        return "line1\n" +
               "line2\n" +
               "line3";
    }

    /**
     * @param x value
     * @throws Exception undeclared
     */
    public String pad(int size, char c, Long raw) {
        Long id = raw == null ? -1L : raw;
        if (id.longValue() < 0) {
            return "";
        }
        StringBuilder sb = new StringBuilder();
        for (int i = size; i > 0; i--) {
            sb.append(c);
        }
        return sb.toString();
    }

    public static boolean containsAny(Collection<String> c, String[] arr) {
        Collection raw = c;
        if (raw.isEmpty()) {
            return false;
        } else {
            for (String s : arr) {
                if (c.contains(s)) {
                    return true;
                }
            }
            return false;
        }
    }

    public int verify(String a, String b) {
        if (!isInvalid(a)) {
            return 1;
        }
        if (!isInvalid(b)) {
            return 2;
        }
        return 0;
    }

    private boolean isInvalid(String s) {
        return s.isEmpty();
    }

    @Override
    public String render(String input, String locale) {
        return input.trim();
    }
}
"#;
    let (root, _engine) = workspace(&[
        ("Limit.java", anno),
        ("NullMarked.java", jspecify),
        ("Contract.java", marked),
        ("Sample.java", sample),
    ])?;
    std::fs::create_dir_all(root.path().join(".idea"))?;
    std::fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17" project-jdk-name="jdk17" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    let engine = rivo_engine::Engine::new(&[root.path().into()], rivo_engine::Config::default())?;
    let rows = findings(&engine, "Sample", "warning").await?;
    let has = |id: &str, desc: &str| {
        rows.iter()
            .any(|d| d["inspectionId"] == id && d["description"] == desc)
    };
    assert!(
        has(
            "DefaultAnnotationParam",
            "Redundant default parameter value assignment"
        ),
        "{rows:?}"
    );
    assert!(
        has(
            "TextBlockMigration",
            "Concatenation can be replaced with text block"
        ),
        "{rows:?}"
    );
    assert!(
        has(
            "JavadocDeclaration",
            "Exception is not declared to be thrown by method pad"
        ),
        "{rows:?}"
    );
    assert!(
        has("WrapperTypeMayBePrimitive", "Type may be primitive"),
        "{rows:?}"
    );
    assert!(
        has(
            "StringRepeatCanBeUsed",
            "Can be replaced with 'String.repeat()'"
        ),
        "{rows:?}"
    );
    assert!(
        has(
            "IfStatementWithIdenticalBranches",
            "Common part can be extracted removing branch"
        ),
        "{rows:?}"
    );
    assert!(
        has(
            "RawUseOfParameterizedType",
            "Raw use of parameterized class 'Collection'"
        ),
        "{rows:?}"
    );
    assert!(
        has(
            "BooleanMethodIsAlwaysInverted",
            "Calls to boolean method 'isInvalid()' are always inverted"
        ),
        "{rows:?}"
    );
    assert!(
        has(
            "NullableProblems",
            "Not annotated method overrides method annotated with @NullMarked"
        ),
        "{rows:?}"
    );
    // `input` is unconditionally dereferenced (`input.trim()`) -> inferred `@NotNull`, so only `locale` is warned!
    let param_nulls: Vec<_> = rows
        .iter()
        .filter(|d| {
            d["inspectionId"] == "NullableProblems"
                && d["description"] == "Not annotated parameter overrides @NullMarked parameter"
        })
        .collect();
    assert_eq!(param_nulls.len(), 1, "{rows:?}");
    Ok(())
}

#[tokio::test]
async fn round4_idea_bytecode_aligned_inspections_and_annotation_calls() -> Result<()> {
    use rivo_engine::{Config, Engine};
    use serde_json::json;
    let mode_enum = r#"package tester;
public enum Mode { AUTO, MANUAL }
"#;
    let config_anno = r#"package tester;
public @interface Config {
    public String name() default "";
    Mode mode() default Mode.AUTO;
}
"#;
    let pkg_helper = r#"package tester;
class PackageHidden {}
"#;
    let sample = r#"package tester;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.Optional;
import java.util.function.Function;

/**
 * Leading paragraph.
 *
 * Second paragraph without p tag.
 */
public class Round4 {
    private String assignedInCtor;
    private int period = 5;

    public Round4(String s) {
        this.assignedInCtor = s;
    }

    public PackageHidden expose() {
        return new PackageHidden();
    }

    /**
     * @param input
     * @throws IllegalStateException
     */
    @Config(name = "", mode = Mode.AUTO)
    public String work(String input, Optional<String> maybe, long elapsed) throws Exception {
        /** dangling */
        Deque<String> d;
        d = new ArrayDeque<String>();
        Function<String, String> f = x -> { return x.trim(); };
        Integer boxed = Integer.valueOf(42);
        try {
            if (elapsed < period * 60 * 1000) {
                d.add(f.apply(input));
            }
        } catch (RuntimeException e) {
        }
        try {
            d.add(String.valueOf(boxed));
        } catch (RuntimeException ignored) {
        }
        StringBuffer buf = new StringBuffer();
        buf.append(assignedInCtor);
        buf.append(maybe.get());
        return buf.toString();
    }

    public Integer echo(Integer v) {
        return v.intValue();
    }

    public String safeOptional(Optional<String> opt) {
        if (opt.isPresent()) {
            return opt.get();
        }
        return Optional.of("ok").get();
    }
}
"#;
    let root = tempfile::tempdir()?;
    let pkg = root.path().join("src/main/java/tester");
    std::fs::create_dir_all(&pkg)?;
    std::fs::write(pkg.join("Mode.java"), mode_enum)?;
    std::fs::write(pkg.join("Config.java"), config_anno)?;
    std::fs::write(pkg.join("PackageHidden.java"), pkg_helper)?;
    std::fs::write(pkg.join("Round4.java"), sample)?;

    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let cfg_res = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/tester/Config.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let cfg_rows = cfg_res["errors"].as_array().unwrap();
    assert!(
        cfg_rows
            .iter()
            .any(|d| d["description"] == "Modifier 'public' is redundant for interface members"),
        "{cfg_rows:?}"
    );

    let res = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/tester/Round4.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let rows = res["errors"].as_array().unwrap();
    let has_desc = |needle: &str| rows.iter().any(|d| d["description"] == needle);
    // `DefaultAnnotationParam`: `name = ""` IS flagged, `mode = Mode.AUTO` is NOT (`AnnotationUtil.equal`).
    let default_param_hits: Vec<_> = rows
        .iter()
        .filter(|d| d["description"] == "Redundant default parameter value assignment")
        .collect();
    assert_eq!(default_param_hits.len(), 1, "{rows:?}");
    assert!(
        has_desc("Field 'assignedInCtor' may be 'final'"),
        "{rows:?}"
    );
    assert!(
        has_desc("Class 'PackageHidden' is exposed outside its defined visibility scope"),
        "{rows:?}"
    );
    assert!(has_desc("Blank line will be ignored"), "{rows:?}");
    assert!(
        has_desc("'@param input' tag description is missing"),
        "{rows:?}"
    );
    assert!(has_desc("'@throws' tag description is missing"), "{rows:?}");
    assert!(has_desc("Dangling Javadoc comment"), "{rows:?}");
    assert!(
        has_desc("Explicit type argument String can be replaced with <>"),
        "{rows:?}"
    );
    assert!(
        has_desc("Statement lambda can be replaced with expression lambda"),
        "{rows:?}"
    );
    assert!(has_desc("Unnecessary boxing"), "{rows:?}");
    assert!(has_desc("Unnecessary unboxing"), "{rows:?}");
    assert!(has_desc("Empty 'catch' block"), "{rows:?}");
    // Only the non-ignored catch block must be flagged.
    assert_eq!(
        rows.iter()
            .filter(|d| d["description"] == "Empty 'catch' block")
            .count(),
        1,
        "{rows:?}"
    );
    assert!(
        has_desc("period * 60 * 1000: integer multiplication implicitly cast to long"),
        "{rows:?}"
    );
    assert!(
        has_desc("'StringBuffer buf' may be declared as 'StringBuilder'"),
        "{rows:?}"
    );
    assert!(
        has_desc("'StringBuffer buf' can be replaced with 'String'"),
        "{rows:?}"
    );
    assert!(
        has_desc("Exception 'java.lang.Exception' is never thrown in the method"),
        "{rows:?}"
    );
    if rivo_toolchain::jdk::java_home().is_some() {
        let opt_hits: Vec<_> = rows
            .iter()
            .filter(|d| d["description"] == "'Optional.get()' without 'isPresent()' check")
            .collect();
        assert_eq!(opt_hits.len(), 1, "{rows:?}");
    }

    // Annotation attribute element: appears in INCOMING_CALLS of `Config.name`,
    // and must NOT appear in OUTGOING_CALLS of `Round4.work`.
    let incoming = engine
        .call(
            "analyze_calls",
            json!({
                "symbolFqn": "tester.Config.name",
                "analysisKind": "INCOMING_CALLS",
                "depth": 1
            }),
            Default::default(),
        )
        .await?;
    let incoming_str = incoming.as_str().unwrap_or("");
    assert!(incoming_str.contains("work("), "{incoming_str}");

    let outgoing = engine
        .call(
            "analyze_calls",
            json!({
                "symbolFqn": "tester.Round4.work",
                "analysisKind": "OUTGOING_CALLS",
                "depth": 1
            }),
            Default::default(),
        )
        .await?;
    let outgoing_str = outgoing.as_str().unwrap_or("");
    assert!(!outgoing_str.contains("name()"), "{outgoing_str}");
    assert!(!outgoing_str.contains("mode()"), "{outgoing_str}");
    Ok(())
}

#[tokio::test]
async fn round5_nullable_dfa_unused_return_field_local_javadoc_ref_and_regexp() -> Result<()> {
    use rivo_engine::{Config, Engine};
    use serde_json::json;

    let mapper = r#"package tester;
public interface StoreMapper {
    int deleteById(long id);
    int countById(long id);
}
"#;
    let exc = r#"package tester;
/**
 * Mirrors {@link MissingRef#missingCall()} and {@link String#length()}.
 */
public final class CustomError extends RuntimeException {
    private static final long serialVersionUID = 1L;
    private String detail;

    public CustomError(String msg) {
        super(msg);
    }

    public String getDetail() {
        return detail;
    }

    @Override
    public String getMessage() {
        return super.getMessage();
    }
}
"#;
    let service = r#"package tester;
import java.util.Arrays;
import java.util.regex.Pattern;

public class Round5 {
    private static final String ALLOWED = "[a-zA-Z0-9_\\ \\,\\.\\[]+";
    private String singleMethodPrefix = "view/";
    private String sharedPrefix = "api/";
    private final StoreMapper mapper;

    public Round5(StoreMapper mapper) {
        this.mapper = mapper;
    }

    public static String maybeText(boolean ok) {
        if (ok) {
            return "yes";
        }
        return null;
    }

    public static byte[] maybeBytes(boolean ok) {
        if (ok) {
            return new byte[4];
        }
        return null;
    }

    public int run(boolean ok, String raw) {
        mapper.deleteById(1L);
        int c = mapper.countById(1L);
        byte[] data = maybeBytes(ok);
        byte[] copy = Arrays.copyOf(data, data.length);
        int n = maybeText(ok).length();
        boolean valid = raw.matches(ALLOWED) && Pattern.compile("[\\d]+").matcher(raw).matches();
        return c + copy.length + n + (valid ? 1 : 0) + (singleMethodPrefix + sharedPrefix).length();
    }

    public String other() {
        return sharedPrefix + new CustomError("x").getMessage();
    }
}
"#;
    let root = tempfile::tempdir()?;
    let pkg = root.path().join("src/main/java/tester");
    std::fs::create_dir_all(&pkg)?;
    std::fs::write(pkg.join("StoreMapper.java"), mapper)?;
    std::fs::write(pkg.join("CustomError.java"), exc)?;
    std::fs::write(pkg.join("Round5.java"), service)?;

    let engine = Engine::new(&[root.path().into()], Config::default())?;

    // 1. UnusedReturnValue on StoreMapper: `deleteById` flagged, `countById` NOT flagged.
    let mapper_res = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/tester/StoreMapper.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let mapper_rows = mapper_res["errors"].as_array().unwrap();
    let unused_ret: Vec<_> = mapper_rows
        .iter()
        .filter(|d| d["description"] == "Return value of the method is never used")
        .collect();
    assert_eq!(unused_ret.len(), 1, "{mapper_rows:?}");
    assert_eq!(unused_ret[0]["line"], 3, "{mapper_rows:?}");

    // 2. JavadocReference (ERROR, even with errorsOnly=true) + RuntimeException platform parent unused method.
    let exc_errs = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/tester/CustomError.java", "errorsOnly": true}),
            Default::default(),
        )
        .await?;
    let exc_err_rows = exc_errs["errors"].as_array().unwrap();
    assert!(
        exc_err_rows
            .iter()
            .any(|d| d["description"] == "Cannot resolve symbol 'MissingRef'"),
        "{exc_err_rows:?}"
    );
    assert!(
        exc_err_rows
            .iter()
            .any(|d| d["description"] == "Cannot resolve symbol 'missingCall()'"),
        "{exc_err_rows:?}"
    );
    assert!(
        !exc_err_rows
            .iter()
            .any(|d| d["description"].as_str().unwrap_or("").contains("String")),
        "{exc_err_rows:?}"
    );

    let exc_all = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/tester/CustomError.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let exc_all_rows = exc_all["errors"].as_array().unwrap();
    assert!(
        exc_all_rows
            .iter()
            .any(|d| d["description"] == "Method 'getDetail()' is never used"),
        "{exc_all_rows:?}"
    );
    assert!(
        !exc_all_rows
            .iter()
            .any(|d| d["description"] == "Method 'getMessage()' is never used"),
        "{exc_all_rows:?}"
    );

    // 3. Round5: inferred @Nullable -> NPE + Arrays.copyOf Argument might be null (without duplicate Dereference),
    // FieldCanBeLocal (only singleMethodPrefix), and RegExpRedundantEscape (3 escapes, NOT `\\[` or `\\d`).
    let svc_res = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/tester/Round5.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let svc_rows = svc_res["errors"].as_array().unwrap();
    let has = |desc: &str| svc_rows.iter().any(|d| d["description"] == desc);
    assert!(
        has("Method invocation 'length' may produce 'NullPointerException'"),
        "{svc_rows:?}"
    );
    assert!(has("Argument 'data' might be null"), "{svc_rows:?}");
    assert!(
        !has("Dereference of 'data' may produce 'NullPointerException'"),
        "{svc_rows:?}"
    );
    let field_local_hits: Vec<_> = svc_rows
        .iter()
        .filter(|d| d["description"] == "Field can be converted to a local variable")
        .collect();
    assert_eq!(field_local_hits.len(), 1, "{svc_rows:?}");
    assert_eq!(field_local_hits[0]["line"], 7, "{svc_rows:?}");
    assert!(
        has("Redundant character escape '\\\\ ' in RegExp"),
        "{svc_rows:?}"
    );
    assert!(
        has("Redundant character escape '\\\\,' in RegExp"),
        "{svc_rows:?}"
    );
    assert!(
        has("Redundant character escape '\\\\.' in RegExp"),
        "{svc_rows:?}"
    );
    assert!(
        !has("Redundant character escape '\\\\[' in RegExp"),
        "{svc_rows:?}"
    );
    assert!(
        !has("Redundant character escape '\\\\d' in RegExp"),
        "{svc_rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn round6_bytecode_nonnull_inference_deprecated_used_and_ctor_field_local() -> Result<()> {
    use rivo_engine::{Config, Engine};
    use serde_json::json;

    let root = tempfile::tempdir()?;
    let pkg = root.path().join("src/main/java/tester");
    std::fs::create_dir_all(&pkg)?;

    // Build a real compiled library JAR with multi-hop Objects.requireNonNull,
    // direct deref, null-safe early return, and caught-NPE fallback.
    let has_jdk = rivo_toolchain::jdk::java_home().is_some();
    if let Some(jdk) = rivo_toolchain::jdk::java_home() {
        let lib_src = root.path().join("libsrc/ext");
        let lib_out = root.path().join("libout");
        let lib_dir = root.path().join("lib");
        std::fs::create_dir_all(&lib_src)?;
        std::fs::create_dir_all(&lib_out)?;
        std::fs::create_dir_all(&lib_dir)?;
        std::fs::write(
            lib_src.join("BaseHelper.java"),
            r#"package ext;
import java.util.Objects;
public class BaseHelper {
    public String requireViaObjects(String s) {
        return Objects.requireNonNull(s, "s");
    }
}
"#,
        )?;
        std::fs::write(
            lib_src.join("LibApi.java"),
            r#"package ext;
public final class LibApi extends BaseHelper {
    public static int viaDelegation(String s) {
        return new LibApi().requireViaObjects(s).length();
    }
    public static int directDeref(String s) {
        return s.length();
    }
    public static int explicitGuard(String s) {
        if (s == null) {
            throw new IllegalArgumentException();
        }
        return s.length();
    }
    public static int nullSafe(String s) {
        if (s == null) {
            return 0;
        }
        return s.length();
    }
    public static int caughtFallback(String s) {
        try {
            return s.length();
        } catch (Exception e) {
            return -1;
        }
    }
}
"#,
        )?;
        let javac = jdk.join(if cfg!(windows) {
            "bin/javac.exe"
        } else {
            "bin/javac"
        });
        let jar = jdk.join(if cfg!(windows) {
            "bin/jar.exe"
        } else {
            "bin/jar"
        });
        let status = std::process::Command::new(&javac)
            .args(["-d"])
            .arg(&lib_out)
            .arg(lib_src.join("BaseHelper.java"))
            .arg(lib_src.join("LibApi.java"))
            .status()?;
        assert!(status.success(), "javac failed");
        let status = std::process::Command::new(&jar)
            .args(["cf"])
            .arg(lib_dir.join("ext.jar"))
            .args(["-C"])
            .arg(&lib_out)
            .arg(".")
            .status()?;
        assert!(status.success(), "jar failed");
        std::fs::remove_dir_all(root.path().join("libsrc"))?;
        std::fs::remove_dir_all(&lib_out)?;
    }

    let consumer = if has_jdk {
        r#"package tester;
import ext.LibApi;

public class Consumer {
    private final String ctorTemp;
    private final String kept;

    public Consumer(String raw) {
        this.ctorTemp = raw.trim();
        this.kept = ctorTemp.toUpperCase();
    }

    public String getKept() {
        return kept;
    }

    public static String maybe(boolean ok) {
        return ok ? "abc" : null;
    }

    public int testCalls(boolean ok) {
        String a = maybe(ok);
        String b = maybe(ok);
        String c = maybe(ok);
        String d = maybe(ok);
        String e = maybe(ok);
        return LibApi.viaDelegation(a)
            + LibApi.directDeref(b)
            + LibApi.explicitGuard(c)
            + LibApi.nullSafe(d)
            + LibApi.caughtFallback(e);
    }

    @Deprecated
    public static class StillUsed {}

    @Deprecated
    public static class UnusedDeprecated {}

    public Object make() {
        return new StillUsed();
    }
}
"#
    } else {
        r#"package tester;
public class Consumer {
    private final String ctorTemp;
    private final String kept;

    public Consumer(String raw) {
        this.ctorTemp = raw.trim();
        this.kept = ctorTemp.toUpperCase();
    }

    public String getKept() {
        return kept;
    }

    @Deprecated
    public static class StillUsed {}

    @Deprecated
    public static class UnusedDeprecated {}

    public Object make() {
        return new StillUsed();
    }
}
"#
    };
    std::fs::write(pkg.join("Consumer.java"), consumer)?;

    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let res = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/tester/Consumer.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let rows = res["errors"].as_array().unwrap();
    let has = |desc: &str| rows.iter().any(|d| d["description"] == desc);

    // Constructor write-before-read `FieldCanBeLocal`: `ctorTemp` flagged, `kept` NOT flagged.
    let fl_hits: Vec<_> = rows
        .iter()
        .filter(|d| d["description"] == "Field can be converted to a local variable")
        .collect();
    assert_eq!(fl_hits.len(), 1, "{rows:?}");

    // `DeprecatedIsStillUsed`: `StillUsed` flagged, `UnusedDeprecated` NOT flagged.
    assert!(
        has("Deprecated member 'StillUsed' is still used"),
        "{rows:?}"
    );
    assert!(
        !has("Deprecated member 'UnusedDeprecated' is still used"),
        "{rows:?}"
    );

    if has_jdk {
        // Bytecode `NonNullInAnalysis`: `a` (multi-hop delegation), `b` (direct deref), `c` (explicit throw)
        // must be flagged; `d` (null-safe) and `e` (caught fallback) must NOT be flagged.
        assert!(has("Argument 'a' might be null"), "{rows:?}");
        assert!(has("Argument 'b' might be null"), "{rows:?}");
        assert!(has("Argument 'c' might be null"), "{rows:?}");
        assert!(!has("Argument 'd' might be null"), "{rows:?}");
        assert!(!has("Argument 'e' might be null"), "{rows:?}");
    }
    Ok(())
}

#[tokio::test]
async fn round7_cross_repo_idea_alignment_checks() -> Result<()> {
    use rivo_engine::{Config, Engine};
    use serde_json::json;

    let root = tempfile::tempdir()?;
    let pkg = root.path().join("src/main/java/r7");
    std::fs::create_dir_all(&pkg)?;
    std::fs::write(
        root.path().join("pom.xml"),
        r#"<project>
  <modelVersion>4.0.0</modelVersion>
  <groupId>r7</groupId>
  <artifactId>r7</artifactId>
  <version>1.0</version>
  <properties>
    <maven.compiler.source>8</maven.compiler.source>
    <maven.compiler.target>8</maven.compiler.target>
  </properties>
</project>
"#,
    )?;
    // A `.java` file containing a literal NUL byte inside a string literal must not break indexing.
    std::fs::write(
        pkg.join("NulFuzz.java"),
        b"package r7;\npublic class NulFuzz { public static final String S = \"a\0b\"; }\n",
    )?;
    // Package-level generic interface `Builder<T>` + custom RuntimeException + deprecated caller.
    std::fs::write(
        pkg.join("Builder.java"),
        r#"package r7;
public interface Builder<T> {
    @SuppressWarnings("rawtypes")
    Builder RAW_NOP = () -> null;

    T build();
}
"#,
    )?;
    std::fs::write(
        pkg.join("CustomRtException.java"),
        "package r7;\npublic class CustomRtException extends RuntimeException {}\n",
    )?;
    std::fs::write(
        pkg.join("DeprecatedCaller.java"),
        r#"package r7;
@Deprecated
public class DeprecatedCaller {
    public void call() {
        Samples.onlyUsedByDeprecated();
    }
}
"#,
    )?;
    std::fs::write(
        pkg.join("BaseInit.java"),
        r#"package r7;
public abstract class BaseInit<T, E extends Exception> {
    protected abstract T initialize() throws E;
}
"#,
    )?;
    std::fs::write(
        pkg.join("Samples.java"),
        r#"package r7;
import java.io.IOException;
import java.util.concurrent.Callable;

public class Samples extends BaseInit<String, Exception> implements Appendable {
    public static final Samples SUB_INST = new PublicSub();
    private static final Samples SAFE_PRIV = new PrivateSingleSub();

    public static class PublicSub extends Samples {}
    private static final class PrivateSingleSub extends Samples {}

    public static class Builder implements r7.Builder<Samples> {
        @Override
        public Samples build() { return new Samples(); }
    }

    public static Builder builder() {
        return new Builder();
    }

    /**
     * Summary.
     * <pre>
     * code();
     * </pre>
     *
     * After pre block is allowed.
     *
     * Plain blank line is ignored.
     *
     * @param flag input flag
     * @return boxed boolean
     * @throws CustomRtException when bad
     */
    public static Boolean checkBoxing(boolean flag, Integer value, Integer a, Integer b, double d) {
        String s = String.format("%f", Double.valueOf(d));
        boolean eq = value.intValue() == 0 && a.intValue() == b.intValue();
        String uni = "\u00C4\u0000\u00A0";
        char[] buf = new char[4];
        new StringBuilder("abcd").getChars(0, 4, buf, 0);
        if (eq && !s.isEmpty() && !uni.isEmpty()) {
            return Boolean.valueOf(flag);
        }
        return Boolean.FALSE;
    }

    public static String[] cloneArray(String[] arr) {
        if (arr == null) {
            return null;
        }
        return arr.clone();
    }

    public int useClone() {
        String[] copy = cloneArray(new String[] {"x"});
        return copy.length;
    }

    @Deprecated
    public static void onlyUsedByDeprecated() {}

    @Override
    protected String initialize() throws Exception {
        if (System.nanoTime() == 0) {
            throw new Exception();
        }
        return "ok";
    }

    public class InnerTask implements Callable<String> {
        @Override
        public String call() throws Exception {
            return initialize();
        }
    }

    @Override
    public Samples append(CharSequence csq) { return this; }
    @Override
    public Samples append(CharSequence csq, int start, int end) { return this; }
    @Override
    public Samples append(char c) { return this; }
    public Samples append(Object obj) { return this; }

    public void useAppend(Object o) {
        append(o);
    }
}
"#,
    )?;

    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let builder_res = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/r7/Builder.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let builder_rows = builder_res["errors"].as_array().unwrap();
    assert!(
        !builder_rows
            .iter()
            .any(|d| d["description"].as_str().unwrap_or("").contains("Raw use")),
        "interface constant @SuppressWarnings(\"rawtypes\") must suppress rawtypes: {builder_rows:?}"
    );

    let res = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/r7/Samples.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let rows = res["errors"].as_array().unwrap();
    let has = |desc: &str| rows.iter().any(|d| d["description"] == desc);

    // UnnecessaryUnicodeEscape: `\u00C4` flagged, `\u0000` and `\u00A0` NOT flagged.
    assert!(
        has("Unicode escape sequence '\\u00C4' can be replaced with 'Ä'"),
        "{rows:?}"
    );
    assert!(
        !rows
            .iter()
            .any(|d| d["description"].as_str().unwrap_or("").contains("\\u0000")),
        "{rows:?}"
    );
    assert!(
        !rows
            .iter()
            .any(|d| d["description"].as_str().unwrap_or("").contains("\\u00A0")),
        "{rows:?}"
    );

    // StaticInitializerReferencesSubClass: PublicSub flagged, PrivateSingleSub NOT flagged.
    assert!(
        has(
            "Referencing subclass PublicSub from superclass Samples initializer might lead to class loading deadlock"
        ),
        "{rows:?}"
    );
    assert!(
        !rows.iter().any(|d| {
            d["description"]
                .as_str()
                .unwrap_or("")
                .contains("PrivateSingleSub")
        }),
        "{rows:?}"
    );

    // Enclosing class nested `Builder` shadows package-level generic `r7.Builder<T>`.
    assert!(
        !rows
            .iter()
            .any(|d| d["description"].as_str().unwrap_or("").contains("Raw use")),
        "{rows:?}"
    );

    // JavadocBlankLines: only the plain blank line is flagged, NOT the blank line after `</pre>`.
    let blank_hits: Vec<_> = rows
        .iter()
        .filter(|d| d["description"] == "Blank line will be ignored")
        .collect();
    assert_eq!(blank_hits.len(), 1, "{rows:?}");

    // Custom RuntimeException in @throws is unchecked and must NOT be flagged.
    assert!(
        !rows.iter().any(|d| d["description"]
            .as_str()
            .unwrap_or("")
            .contains("CustomRtException")),
        "{rows:?}"
    );

    // UnnecessaryBoxing (String.format + return Boolean.valueOf) & UnnecessaryUnboxing (`value.intValue() == 0`, NOT `a.intValue() == b.intValue()`).
    let boxing_hits: Vec<_> = rows
        .iter()
        .filter(|d| d["description"] == "Unnecessary boxing")
        .collect();
    assert_eq!(boxing_hits.len(), 2, "{rows:?}");
    let unboxing_hits: Vec<_> = rows
        .iter()
        .filter(|d| d["description"] == "Unnecessary unboxing")
        .collect();
    assert_eq!(unboxing_hits.len(), 1, "{rows:?}");

    // DeprecatedIsStillUsed: usage solely inside @Deprecated DeprecatedCaller is excluded.
    assert!(
        !has("Deprecated member 'onlyUsedByDeprecated' is still used"),
        "{rows:?}"
    );

    // StringBuilder.getChars on Java 8 must NOT report Java 25 requirement.
    assert!(
        !rows
            .iter()
            .any(|d| d["description"].as_str().unwrap_or("").contains("getChars")),
        "{rows:?}"
    );

    // Appendable override without throws IOException must NOT report Unhandled exception.
    assert!(
        !rows.iter().any(|d| {
            d["description"]
                .as_str()
                .unwrap_or("")
                .contains("Unhandled exception")
        }),
        "{rows:?}"
    );

    // Inner class call() invoking enclosing class generic initialize() must NOT report RedundantThrows.
    assert!(
        !rows.iter().any(|d| {
            d["description"]
                .as_str()
                .unwrap_or("")
                .contains("is never thrown in the method")
        }),
        "{rows:?}"
    );

    // Parameter null-forwarding `cloneArray` is a `null -> null` contract, NOT unconditionally @Nullable.
    assert!(
        !rows.iter().any(|d| {
            d["description"]
                .as_str()
                .unwrap_or("")
                .contains("NullPointerException")
        }),
        "{rows:?}"
    );

    Ok(())
}

#[tokio::test]
async fn round8_modifier_safevarargs_and_javadoc_overload_return_value_checks() -> Result<()> {
    use rivo_engine::{Config, Engine};
    use serde_json::json;

    let source = r#"package tester;

import java.util.stream.IntStream;

public final class Round8Style {
    @SuppressWarnings("rawtypes")
    private static Object NUL = new Object();

    protected Round8Style() {}

    protected void helper() {}

    @Override
    protected Object clone() throws CloneNotSupportedException {
        return super.clone();
    }

    @SafeVarargs
    public static IntStream ofInts(final int... values) {
        return values == null ? IntStream.empty() : IntStream.of(values);
    }

    @SafeVarargs
    public static <T> T first(final T... values) {
        return values.length == 0 ? null : values[0];
    }

    /**
     * See {@link #append(String)} for details.
     */
    public Round8Style append(int n) {
        return append(String.valueOf(n));
    }

    public Round8Style append(String s) {
        return this;
    }

    public static void main(String[] args) {
        Round8Style r = new Round8Style();
        r.helper();
        r.append(1);
        r.append("a");
        ofInts(1, 2);
        first("x");
        System.out.println(NUL);
    }
}
"#;
    let root = tempfile::tempdir()?;
    let pkg = root.path().join("src/main/java/tester");
    std::fs::create_dir_all(&pkg)?;
    std::fs::write(pkg.join("Round8Style.java"), source)?;

    let engine = Engine::new(&[root.path().into()], Config::default())?;
    let res = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/tester/Round8Style.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let rows = res["errors"].as_array().unwrap();

    // 1. `@SuppressWarnings`-annotated private static field is still flagged `FieldMayBeFinal`.
    assert!(
        rows.iter()
            .any(|d| d["description"] == "Field 'NUL' may be 'final'"),
        "{rows:?}"
    );

    // 2. `ProtectedMemberInFinalClass`: flags ctor (line 9) and `helper` (line 11), NOT `@Override clone` (line 14).
    let prot_lines: Vec<u64> = rows
        .iter()
        .filter(|d| d["description"] == "Class member declared 'protected' in 'final' class")
        .filter_map(|d| d["line"].as_u64())
        .collect();
    assert_eq!(prot_lines, vec![9, 11], "{rows:?}");

    // 3. `SafeVarargsOnReifiableType`: flags `final int... values` at `int` column (42), NOT generic `T...`.
    let varargs_hits: Vec<_> = rows
        .iter()
        .filter(|d| d["description"] == "@SafeVarargs is not applicable to reifiable types")
        .collect();
    assert_eq!(varargs_hits.len(), 1, "{rows:?}");
    assert_eq!(varargs_hits[0]["line"], 19, "{varargs_hits:?}");
    assert_eq!(varargs_hits[0]["column"], 42, "{varargs_hits:?}");

    // 4. `UnusedReturnValue`: Javadoc `{@link #append(String)}` exempts `append(String)` (matching IDEA).
    assert!(
        !rows.iter().any(|d| {
            d["description"] == "Return value of the method is never used" && d["line"] == 35
        }),
        "{rows:?}"
    );

    Ok(())
}

#[tokio::test]
async fn round9_boxing_overloads_type_params_casts_hashcode_objects_equals_and_javadoc()
-> Result<()> {
    use rivo_engine::{Config, Engine};
    use serde_json::json;

    let legacy = r#"package tester;

@Deprecated
public class OldHelper {}
"#;
    let pkg_info = r#"/**
 * Legacy type {@link tester.OldHelper} is deprecated.
 * <pre><code>
 * String u = "http://example.org/plain";
 * </code></pre>
 * Multiline anchor <a href=
 *     "https://example.org/linked">linked</a>.
 */
package tester;
"#;
    let source = r#"package tester;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.ObjectInputStream;
import java.util.function.Consumer;

interface UnusedGeneric<T> {
    int size();
}

public class Round9 {
    private final double value;

    public Round9(double value) {
        this.value = value;
    }

    static Object[] add(Object[] arr, Object elem) { return arr; }
    static int[] add(int[] arr, int elem) { return arr; }

    static String fmt(int a, int b) { return a + ":" + b; }
    static String fmt(Integer a, Integer b) { return a + ":" + b; }

    static void varCall(String msg, Object... values) {}
    static void closeQuietly(AutoCloseable c, Consumer<Exception> handler) {}

    public static <A, R> R collect(R init) {
        return init;
    }

    public static <T> T castLocal(Object raw) {
        return (T) raw;
    }

    @SuppressWarnings("unchecked")
    public static <T> T suppressedCast(Object raw) {
        return (T) raw;
    }

    static class SubOis extends ObjectInputStream {
        SubOis(ByteArrayInputStream in) throws IOException { super(in); }
    }

    public static <T> T castInherited(SubOis in) throws IOException, ClassNotFoundException {
        return (T) in.readObject();
    }

    public static boolean eq(Object o1, Object o2) {
        return o1 == null ? o2 == null : o1.equals(o2);
    }

    @Override
    public int hashCode() {
        final long bits = Double.doubleToLongBits(value);
        return (int) (bits ^ bits >>> 32);
    }

    public static int longHash(long v) {
        return (int) (v ^ v >>> 32);
    }

    public static void exercise(Object[] arr, int i, AutoCloseable c) {
        add(arr, Integer.valueOf(i));
        fmt(Integer.valueOf(i), null);
        varCall("m", Integer.valueOf(i));
        closeQuietly(c, (Consumer<Exception>) null);
    }
}
"#;
    let root = tempfile::tempdir()?;
    let pkg = root.path().join("src/main/java/tester");
    std::fs::create_dir_all(&pkg)?;
    std::fs::write(pkg.join("OldHelper.java"), legacy)?;
    std::fs::write(pkg.join("package-info.java"), pkg_info)?;
    std::fs::write(pkg.join("Round9.java"), source)?;

    let engine = Engine::new(&[root.path().into()], Config::default())?;

    // 1. package-info.java: Javadoc Deprecation + plain URL inside <code> (NOT multiline <a href=\n * "...">).
    let pkg_res = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/tester/package-info.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let pkg_rows = pkg_res["errors"].as_array().unwrap();
    assert!(
        pkg_rows
            .iter()
            .any(|d| d["description"] == "'tester.OldHelper' is deprecated"),
        "{pkg_rows:?}"
    );
    let plain_links: Vec<_> = pkg_rows
        .iter()
        .filter(|d| d["description"] == "Link specified as plain text")
        .collect();
    assert_eq!(plain_links.len(), 1, "{pkg_rows:?}");
    assert_eq!(plain_links[0]["line"], 4, "{plain_links:?}");

    // 2. Round9.java checks.
    let res = engine
        .call(
            "get_file_problems",
            json!({"filePath": "src/main/java/tester/Round9.java", "errorsOnly": false}),
            Default::default(),
        )
        .await?;
    let rows = res["errors"].as_array().unwrap();
    let has = |desc: &str| rows.iter().any(|d| d["description"] == desc);

    // UnusedTypeParameter on interface `T` and method `A`.
    assert!(has("Type parameter 'T' is never used"), "{rows:?}");
    assert!(has("Type parameter 'A' is never used"), "{rows:?}");

    // UnnecessaryBoxing on all 3 calls (`add`, `fmt(..., null)`, `varCall`).
    let boxing_hits: Vec<_> = rows
        .iter()
        .filter(|d| d["description"] == "Unnecessary boxing")
        .collect();
    assert_eq!(boxing_hits.len(), 3, "{rows:?}");

    // RedundantCast on `(Consumer<Exception>) null`.
    assert!(
        has("Casting 'null' to 'Consumer<Exception>' is redundant"),
        "{rows:?}"
    );

    // UncheckedCast on `castLocal` (line 33) and `castInherited` (line 46), suppressed on `suppressedCast` (line 38).
    let unchecked_lines: Vec<u64> = rows
        .iter()
        .filter(|d| d["description"] == "Unchecked cast: 'java.lang.Object' to 'T'")
        .filter_map(|d| d["line"].as_u64())
        .collect();
    assert_eq!(unchecked_lines, vec![33, 46], "{rows:?}");

    // EqualsReplaceableByObjectsCall (WeakWarning).
    assert!(
        has(
            "'o1 == null ? o2 == null : o1.equals(o2)' replaceable by 'Objects.equals()' expression"
        ),
        "{rows:?}"
    );

    // UseHashCodeMethod: Double.hashCode() and Long.hashCode().
    assert!(has("Can be replaced with 'Double.hashCode()'"), "{rows:?}");
    assert!(has("Can be replaced with 'Long.hashCode()'"), "{rows:?}");

    Ok(())
}

#[tokio::test]
async fn replacing_type_arguments_must_reproduce_the_inferred_constructor_type() -> Result<()> {
    let source = include_str!("../../../../../tests/fixtures/navigation/diamond/Diamond.java");
    let (root, _engine) = workspace(&[("Diamond.java", source)])?;
    std::fs::create_dir_all(root.path().join(".idea"))?;
    std::fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17"/></project>"#,
    )?;
    let engine = rivo_engine::Engine::new(&[root.path().into()], Default::default())?;
    let rows = findings(&engine, "Diamond", "warning").await?;
    let sites = rows
        .iter()
        .filter(|d| d["inspectionId"] == "Convert2Diamond")
        .map(|d| (d["line"].as_u64().unwrap(), d["column"].as_u64().unwrap()))
        .collect::<Vec<_>>();
    // Includes both arms of a target-typed conditional, independent constructor
    // arguments and wildcard controls without an assignment target.
    assert_eq!(
        sites,
        [
            (16, 66),
            (18, 78),
            (19, 93),
            (20, 78),
            (21, 55),
            (22, 55),
            (25, 58),
            (27, 62),
            (28, 58),
            (29, 52),
            (31, 46),
            (32, 58),
            (33, 58),
            (34, 70),
            (35, 67),
            (39, 58),
            (41, 36),
            (42, 26),
            (43, 50),
            (43, 68),
            (45, 28)
        ]
    );
    Ok(())
}

#[tokio::test]
async fn diamond_inherits_targets_across_project_and_sdk_boundaries() -> Result<()> {
    let source = include_str!("../../../../../tests/fixtures/navigation/diamond/Related.java");
    for level in ["JDK_1_8", "JDK_17"] {
        let (root, _engine) = workspace(&[("Related.java", source)])?;
        std::fs::create_dir_all(root.path().join(".idea"))?;
        std::fs::write(
            root.path().join(".idea/misc.xml"),
            format!(
                r#"<project><component name="ProjectRootManager" languageLevel="{level}"/></project>"#
            ),
        )?;
        let engine = rivo_engine::Engine::new(&[root.path().into()], Default::default())?;
        let rows = findings(&engine, "Related", "warning").await?;
        let sites = rows
            .iter()
            .filter(|d| d["inspectionId"] == "Convert2Diamond")
            .map(|d| (d["line"].as_u64().unwrap(), d["column"].as_u64().unwrap()))
            .collect::<Vec<_>>();
        let mut expected = vec![
            (18, 39),
            (26, 61),
            (27, 62),
            (28, 63),
            (29, 62),
            (30, 73),
            (31, 49),
            (31, 74),
            (32, 94),
            (33, 68),
            (35, 54),
            (37, 32),
            (37, 81),
            (42, 49),
        ];
        if level == "JDK_17" {
            expected.push((45, 54));
        }
        assert_eq!(sites, expected, "{level}");
    }
    Ok(())
}
