"""JDK 8 reference checks for nullability, branching, unboxing and guards."""
from pathlib import Path


BODIES = {
    'Direct': 'String s = null;\nreturn s.length();',
    'Inner': 'String s = null;\nreturn s.trim().length();',
    'Wrapped': 'String s = null;\nreturn (s).length();',
    'Argument': 'String s = null;\nreturn Integer.parseInt(s.trim());',
    'Copy': 'String s = null;\nString t = s;\nreturn t.length();',
    'Blank': 'String s;\ns = null;\nreturn s.length();',
    'Reset': 'String s = args[0];\ns = null;\nreturn s.length();',
    'Unknown': 'String s = args[0];\nreturn s.length();',
    'Maybe': 'String s = args.length > 1 ? args[0] : null;\nreturn s.length();',
    'MaybeNew': 'String s = args.length > 1 ? null : "ok";\nreturn s.length();',
    'MaybeIf': 'String s = null;\nif (args.length > 1) s = args[0];\nreturn s.length();',
    'MaybeElse': 'String s;\nif (args.length > 1) s = null;\nelse s = args[0];\nreturn s.length();',
    'MaybeSkip': 'String s = args[0];\nif (args.length > 1) s = null;\nreturn s.length();',
    'MaybeNever': 'String s = args.length > 1 ? args[0] : null;\nif (s == null) return 0;\nreturn s.length();',
    'MaybeCopy': 'String s = args.length > 1 ? null : "ok";\nString t = s;\nreturn t.length();',
    'Cond': 'return (args.length > 1 ? args[0] : null).length();',
    'Guard': 'String s = args[0];\nif (s == null) return 0;\nreturn s.length();',
    'Reverse': 'String s = args[0];\nif (null != s) return 0;\nreturn s.length();',
    'Nested': 'String s = args[0];\nif (s == null) return s.length();\nreturn 0;',
    'After': 'String s = args[0];\nif (s == null) System.err.print("empty");\nreturn s.length();',
    'Other': 'String s = args[0];\nif (s == null) s = "ok";\nreturn s.length();',
    'Require': 'String s = args[0];\njava.util.Objects.requireNonNull(s);\nreturn s == null ? 1 : 0;',
    'IsNull': 'String s = args[0];\nif (java.util.Objects.isNull(s)) return s.length();\nreturn 1;',
    'NonNull': 'String s = args[0];\nif (java.util.Objects.nonNull(s)) return 1;\nreturn s.length();',
    'Instance': 'Object s = args[0];\nif (s instanceof String && s == null) return 0;\nreturn 1;',
    'LogicAnd': 'String s = args[0];\nreturn s == null && s.isEmpty() ? 1 : 0;',
    'LogicOr': 'String s = args[0];\nreturn s != null || s.isEmpty() ? 1 : 0;',
    'CorrectAnd': 'String s = args[0];\nreturn s != null && s.isEmpty() ? 1 : 0;',
    'CorrectOr': 'String s = args[0];\nreturn s == null || s.isEmpty() ? 1 : 0;',
    'Ternary': 'String s = args[0];\nreturn s == null ? s.length() : 0;',
    'TernaryElse': 'String s = args[0];\nreturn s != null ? 0 : s.length();',
    'TernaryOk': 'String s = args[0];\nreturn s != null ? s.length() : 0;',
    'Impossible': 'String s = args[0];\nif (s == null) return 0;\nif (s == null) return 1;\nreturn s.length();',
    'Known': 'String s = "hello";\nreturn s == null ? 0 : s.length();',
    'Constant': 'String s = null;\nreturn s != null ? s.length() : 0;',
    'Created': 'Object o = new Object();\nreturn o != null ? o.hashCode() : 0;',
    'NewArray': 'int[] a = new int[args.length];\nreturn a == null ? 0 : a.length;',
    'Dereferenced': 'String s = args[0];\nint n = s.length();\nreturn s == null ? 0 : n;',
    'Assert': 'String s = args[0];\nassert s != null;\nreturn s == null ? 0 : s.length();',
    'Consecutive': 'String s = null;\nint n = s.length();\nreturn n + s.hashCode();',
    'DoubleAnd': 'String s = args[0];\nreturn s != null && s == null ? 1 : 0;',
    'Always': 'String s = null;\nif (s == null) return 0;\nreturn s.length();',
    'ArrayLength': 'int[] a = null;\nreturn a.length;',
    'ArrayRead': 'int[] a = null;\nreturn a[0];',
    'ArrayWrite': 'int[] a = null;\na[0] = 3;\nreturn 0;',
    'ArrayMaybe': 'int[] a = args.length == 1 ? null : new int[3];\nreturn a[0];',
    'Field': 'java.awt.Point p = null;\nreturn p.x;',
    'UnboxReturn': 'Integer n = null;\nreturn n;',
    'UnboxLocal': 'Integer n = null;\nint x = n;\nreturn x;',
    'UnboxAdd': 'Integer n = null;\nreturn n + 1;',
    'UnboxBool': 'Boolean b = null;\nreturn b ? 1 : 0;',
    'UnboxMaybe': 'Integer n = args.length > 0 ? 1 : null;\nreturn n;',
    'Sync': 'Object x = null;\nsynchronized (x) { return 1; }',
    'Throw': 'RuntimeException e = null;\nthrow e;',
    'Switch': 'String s = null;\nswitch (s) { case "ok": return 1; default: return 0; }',
    'ForEach': 'String[] a = null;\nfor (String s : a) return s.length();\nreturn 0;',
    'CallRef': 'String s = null;\njava.util.function.IntSupplier c = s::length;\nreturn c.getAsInt();',
    'Lambda': 'String s = null;\njava.util.function.IntSupplier c = () -> s.length();\nreturn c.getAsInt();',
    'While': 'String s = args[0];\nwhile (s != null) s = System.getenv(s);\nreturn s.length();',
    'Changed': 'String s = null;\ns = args[0];\nreturn s.length();',
    'LoopChange': 'String s = null;\nfor (String t : args) s = t;\nreturn s.length();',
    'StringLiteral': 'String s = "null";\nreturn s.length();',
    'Exits': 'String s = args[0];\nif (s == null) throw new IllegalArgumentException();\nreturn s.length();',
    'Suppressed': 'String s = null;\n//noinspection DataFlowIssue\nreturn s.length();',
    'SuppressedAlt': 'String s = null;\n//noinspection ConstantConditions\nreturn s.length();',
    'Unicode': 'String s = null;\nreturn "😀".hashCode() + s.length();',
}


def sources(bodies=BODIES):
    for name, body in bodies.items():
        path = Path('src/nulls') / (name + '.java')
        lines = body.replace('\n', '\n        ')
        yield path, f"""package nulls;

public class {name} {{
    public static void main(String[] args) {{
        System.exit(run(args));
    }}

    static int run(String[] args) {{
        {lines}
    }}
}}
"""


def extend(root, bodies=BODIES, library=None, generate=sources):
    for path, source in (library or {}).items():
        file = root / 'src' / path
        file.parent.mkdir(exist_ok=True, parents=True)
        with file.open('x', encoding='utf-8') as out:
            out.write(source)
    for path, text in generate(bodies):
        file = root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        with file.open('x', encoding='utf-8') as out:
            out.write(text)


def cases(root, bodies=BODIES, library=None, generate=sources):
    for path, source in (library or {}).items():
        assert (root / 'src' / path).read_text(encoding='utf-8') == source, f'Changed {path}'
    files = []
    for path, text in generate(bodies):
        assert (root / path).read_text(encoding='utf-8') == text, f'Changed {path}'
        files.append(str(path))
        yield 'get_file_problems', {'filePath': str(path), 'errorsOnly': False}
    for severity in ('error', 'strong_warning', 'warning'):
        for start in range(0, len(files), 10):
            yield 'lint_files', {'files': files[start:start + 10], 'min_severity': severity}
