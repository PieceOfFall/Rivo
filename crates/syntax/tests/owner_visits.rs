//! The totals in this table are the visited counter at the insertion
//! instruction in CallHierarchyAnalyzer.namedDescendants on IU-263.8311.190.
use rivo_core::Budget;
use rivo_syntax::{Lang, parse};

#[test]
fn owner_relative_positions_match_java_8_psi_visits() -> anyhow::Result<()> {
    let cases = [
        ("int v$;", 12, 105),
        ("int v$; ", 12, 117),
        ("public int v$; ", 12, 141),
        ("String v$; ", 12, 141),
        ("int v$ = 0; ", 12, 177),
        ("void v$() {} ", 12, 213),
        ("void v$(int n) {} ", 12, 285),
        ("void v$() { return; } ", 12, 273),
        ("int v$(String x) {return x.length();} ", 12, 489),
        ("/*tag*/ int v$; ", 12, 141),
        ("private static final long v$=42L;\n", 12, 225),
        ("static class I$ { void a() {} } ", 12, 393),
        ("int v$, w$; ", 12, 165),
        ("@Deprecated int v$; ", 12, 201),
        ("int v$; /*t*/\n", 12, 141),
        ("void v$() throws java.io.IOException {} ", 12, 381),
        ("boolean a$; ", 4, 53),
        ("double v$; ", 4, 53),
        ("int[] v$; ", 4, 65),
        ("int [][] v$; ", 4, 77),
        ("String[][] v$; ", 4, 81),
        ("int v$[]; ", 4, 61),
        ("int [] v$ []; ", 4, 81),
        ("java.lang.String v$; ", 4, 93),
        ("java.util.List<String> v$; ", 4, 117),
        ("java.util.Map<String, java.lang.Integer> m$; ", 4, 173),
        ("int n$=1+2; ", 4, 81),
        ("void m$() {int i=0;} ", 4, 129),
        ("void m$() {int i=0, j=i;} ", 4, 161),
        ("boolean f$(int n) {return n > 0;} ", 4, 161),
        ("String f$() { return \"Hello\"; } ", 4, 125),
        ("int f$(int x){return x+1;} ", 4, 149),
        ("@SuppressWarnings(\"unused\") int v$; ", 4, 101),
        ("void f$(){System.out.println(42);} ", 4, 157),
        ("void v$() { String.valueOf(3); } ", 4, 153),
        ("void v$(){ this.toString(); } ", 4, 141),
        ("private static final Object v$=new Object(); ", 4, 129),
        ("interface I$ {void f();} ", 4, 117),
        ("static class Q$ extends Object { } ", 4, 105),
        ("@interface A$ {String title();} ", 4, 129),
        ("enum T$ { FIRST, SECOND; } ", 4, 121),
        ("// Hello world\nlong x$; ", 4, 61),
        ("/** number */ int n$; ", 4, 77),
        ("/** @since 1.0 */ int n$; ", 4, 97),
        ("void v$(final String... names) {} ", 4, 133),
        ("<E> E echo$(E value){return value;} ", 4, 173),
        (
            "int read$(int a,int b){ if(a==0) return b; return a; } ",
            4,
            249,
        ),
        ("int v$(int i){i++; return i;} ", 4, 165),
        ("void m$(){for(int i=0;i<3;i++){} } ", 4, 217),
        ("static int f$(int[] list){return list.length;} ", 4, 169),
        ("int a$(){return this.hashCode();} ", 4, 141),
        ("static void v$(){throw new RuntimeException();} ", 4, 145),
        ("int b$(String v){return v.indexOf('a');} ", 4, 181),
        ("void m$(){ Runnable r=()->{}; } ", 4, 165),
        (
            "void m$(){Runnable r=new Runnable(){public void run(){}};} ",
            4,
            241,
        ),
        ("int f$(){return (1+2)*3;} ", 4, 149),
        ("/**/ int x$; ", 3, 51),
        ("/***/ int x$; ", 3, 57),
        ("/** */ int x$; ", 3, 60),
        ("/**abc*/ int x$; ", 3, 60),
        ("/**abc def*/ int x$; ", 3, 60),
        ("/**abc def */ int x$; ", 3, 60),
        ("/** abc def */ int x$; ", 3, 63),
        ("/** abc   def    ghi */ int x$; ", 3, 63),
        ("/** @return total */ int x$; ", 3, 72),
        ("/** @version v1 */ int x$; ", 3, 78),
        ("/** @param n qty */ int x$; ", 3, 81),
        ("/** @since 1.0 */ int x$; ", 3, 78),
        ("/** @see Other */ int x$; ", 3, 84),
        ("/** @author John Doe */ int x$; ", 3, 72),
        ("/** @deprecated use next */ int x$; ", 3, 72),
        ("/** @throws Exception error */ int x$; ", 3, 90),
        ("/** @throws java.io.IOException */ int x$; ", 3, 111),
        ("/** @foo X */ int x$; ", 3, 78),
        ("/**\n * Foo.\n */ int x$; ", 3, 69),
        ("/**\n * One.\n * Two.\n */ int x$; ", 3, 78),
        (
            "/**\n * Some content.\n * @param x value\n * @return computed\n */ int x$; ",
            3,
            120,
        ),
        ("/**\n * @since 42\n */ int x$; ", 3, 84),
        ("/** {@code int} value */ int x$; ", 3, 81),
        ("/** value: {@link String} */ int x$; ", 3, 93),
        ("/** hello. {@literal String} world */ int x$; ", 3, 84),
        ("/**before\n * @since 1 */ int x$; ", 3, 87),
        ("/** abc  \n * a\n * b\n */ int x$; ", 3, 84),
        ("/** hi. <p>hello</p> */ int x$; ", 3, 63),
        ("/** @param <T> type */ int x$; ", 3, 84),
        ("/** {@link java.lang.String text} */ int x$; ", 3, 120),
        ("/** {@link String#length()} */ int x$; ", 3, 108),
        ("/** @see #zebra() */ int x$; ", 3, 90),
        (
            "/**\n * @return foo bar\n * @deprecated no\n */ int x$; ",
            3,
            102,
        ),
        ("/**\n Foo.\n */ int x$; ", 3, 66),
        ("/**\n *\n * OK.\n *\n */ int x$; ", 3, 81),
        ("/**\n *\n *\n */ int x$; ", 3, 72),
        ("/**\n * @author somebody\n * text\n */ int x$; ", 3, 90),
        ("/** hi @since 1.0 */ int x$; ", 3, 63),
        ("/**@since 1*/ int x$; ", 3, 72),
        ("/** {@code List<T>} */ int x$; ", 3, 81),
        ("/** @serial include */ int x$; ", 3, 72),
        ("/** @exception Exception */ int x$; ", 3, 87),
        ("/** @throws IOException on failure */ int x$; ", 3, 90),
        ("/** @implNote Hello there */ int x$; ", 3, 72),
        ("/** @implSpec Hello there */ int x$; ", 3, 81),
        ("/** @apiNote Hello there */ int x$; ", 3, 81),
        ("/** @author x y */ int x$; ", 3, 72),
        ("/** @deprecated alpha beta */ int x$; ", 3, 72),
        ("/** @value Name */ int x$; ", 3, 78),
        ("/** @hidden word */ int x$; ", 3, 72),
        (
            "/** \n * one\n * @param foo\n * @param bar\n */ int x$; ",
            3,
            117,
        ),
        ("/** {@value #CONST} */ int x$; ", 3, 87),
        ("/** {@inheritDoc} */ int x$; ", 3, 75),
        (
            "/** First.\n * Second line.\n * Third line.\n * @see String\n */ int x$; ",
            3,
            114,
        ),
        ("/**\n * @param a\n *     description\n */ int x$; ", 3, 93),
        ("/** @see java.util.List#size() */ int x$; ", 3, 126),
        (
            "/** A {@link Foo#bar(int,String) method} test */ int x$; ",
            3,
            144,
        ),
        (
            "/**\n * @param list a {@link java.util.List} value.\n * @since 1.5\n */ int x$; ",
            3,
            168,
        ),
        ("/**\n *\n */ int x$; ", 3, 66),
        ("/**\n */ int x$; ", 3, 60),
        ("/**\n Foo\n bar\n */ int x$; ", 3, 72),
        (
            "/**\n * @param foo bar\n * @throws RuntimeException if unavailable\n */ int x$; ",
            3,
            129,
        ),
        ("///\nint x$; ", 3, 54),
        ("/// \nint x$; ", 3, 57),
        ("/// a\nint x$; ", 3, 60),
        ("///a\nint x$; ", 3, 57),
        ("/// a b\nint x$; ", 3, 60),
        ("/// foo bar\n/// hello\nint x$; ", 3, 69),
        ("/// hello.\n/// @param x number\nint x$; ", 3, 90),
        ("/// a\n/// b\n/// c\nint x$; ", 3, 78),
        ("/// @since 1.0\nint x$; ", 3, 72),
        ("///   @param foo john\nint x$; ", 3, 78),
        ("///\n/// hello\n///\nint x$; ", 3, 69),
        ("/// a\n///\n/// hello\nint x$; ", 3, 75),
        ("/// {@link String}\nint x$; ", 3, 84),
        ("/// # Head\nint x$; ", 3, 60),
        ("/// foo\n\n/// bar\nint x$; ", 3, 75),
        ("/// @return x\nint x$; ", 3, 69),
        ("/// x\n  /// y\nint x$; ", 3, 69),
        ("// regular\nint x$; ", 3, 51),
        ("//// multiple\nint x$; ", 3, 63),
        ("/** @serialData example here */ int x$; ", 3, 81),
        ("/** @serialField example here */ int x$; ", 3, 81),
        ("/** @version 1 2 */ int x$; ", 3, 81),
        ("/** @provides Artifact x */ int x$; ", 3, 90),
        ("/** @uses Thing x */ int x$; ", 3, 90),
        ("/** @inheritDoc example here */ int x$; ", 3, 81),
        ("/** @apiNote hello there */ int x$; ", 3, 81),
        ("/** @code hello world */ int x$; ", 3, 81),
        ("/** @todo one two */ int x$; ", 3, 81),
        ("/** @deprecated */ int x$; ", 3, 69),
        ("/** @see \"text here\" */ int x$; ", 3, 72),
        ("/** @see <a href=\"x\">text</a> */ int x$; ", 3, 72),
        (
            "/** @see java.lang.String#substring(int, int) */ int x$; ",
            3,
            150,
        ),
        ("/** @see String#CASE_INSENSITIVE_ORDER */ int x$; ", 3, 93),
        ("/** {@link #other} */ int x$; ", 3, 87),
        (
            "/** @throws java.lang.RuntimeException x */ int x$; ",
            3,
            114,
        ),
        ("/**    @param x value   */ int x$; ", 3, 81),
        ("/**@param a a*/ int x$; ", 3, 78),
        ("/** @return a {@code long} */ int x$; ", 3, 93),
        ("/** Trivial. {@link A#fn(String)} */ int x$; ", 3, 126),
        ("/** A user * 1 / 2 */ int x$; ", 3, 63),
        ("/** @param <T> */ int x$; ", 3, 84),
        ("/** @param <T> foo */ int x$; ", 3, 84),
        ("/** @param <T> foo bar */ int x$; ", 3, 84),
    ];
    let mut source = String::from("package caps;\n");
    for (n, (pattern, repeat, _)) in cases.iter().enumerate() {
        source.push_str(&format!("class Cap{n} {{ "));
        for i in 0..*repeat {
            source.push_str(&pattern.replace('$', &i.to_string()));
        }
        source.push_str("void grab(int zebraProbe) {} }\n");
    }
    let unit = parse(Lang::Java, &source, &Budget::seconds(5))?;
    let mut different = vec![];
    for (n, (pattern, _, expected)) in cases.iter().enumerate() {
        let ty = unit
            .symbols
            .iter()
            .find(|s| s.name == format!("Cap{n}"))
            .unwrap();
        let arg = unit
            .symbols
            .iter()
            .find(|s| s.name == "grab" && ty.extent.contains(&s.at.start))
            .unwrap()
            .params[0]
            .at;
        let position =
            unit.owner_position(arg.start).unwrap() - unit.owner_position(ty.at.start).unwrap() + 1;
        if position != *expected {
            different.push((pattern, expected, position));
        }
    }
    assert!(different.is_empty(), "(input, IDEA, Rivo) {different:?}");
    Ok(())
}

#[test]
fn class_scan_includes_only_bound_leading_comments() -> anyhow::Result<()> {
    let cases = [
        ("/** Hello. */ ", 27),
        ("/** @since 1.5 */\n", 32),
        ("// One.\n", 21),
        ("// One.\n// Two.\n", 23),
        ("/* multi */ ", 21),
        ("/* multi */\n", 21),
        ("/* multi */\n\n", 21),
        ("/** hi*/\n\n", 27),
        ("\n// separate\n", 23),
        ("\n/* multi */ \n", 23),
        ("/** One */\n/** Two. */\n", 27),
        ("/** hi. */\n// more\n", 29),
        ("\n/// markdown\n", 26),
        ("@Deprecated ", 28),
        ("/** hi. */ @Deprecated ", 34),
    ];
    let padding = "int x; ".repeat(800);
    let mut different = Vec::new();
    for (prefix, expected) in cases {
        let src = format!(
            "package caps; {prefix}class Cap {{ void grab(int zebraProbe) {{}} {padding}}}"
        );
        let unit = parse(Lang::Java, &src, &Budget::seconds(5))?;
        let class = unit
            .owner_position(src.find("Cap").unwrap() as u32)
            .unwrap();
        let arg = unit
            .owner_position(src.find("zebraProbe").unwrap() as u32)
            .unwrap();
        let position = arg - class + 1;
        if expected != position {
            different.push((prefix, expected, position));
        }
    }
    assert!(different.is_empty(), "(prefix, IDEA, Rivo) {different:?}");
    Ok(())
}
