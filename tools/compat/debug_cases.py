"""Run a disposable Java 8 application under a real debugger, without a UI."""
from pathlib import Path
import re

FIXTURES = Path(__file__).resolve().parents[2] / "tests/fixtures/jvm"


def sources():
    for name in ("Watch.java", "Range.java"):
        yield Path("src/sample") / name, (FIXTURES / name).read_text(encoding="utf-8")


def extend(root):
    for file, text in sources():
        with (root / file).open("x", encoding="utf-8") as f:
            f.write(text)


def verify(root):
    for file, text in sources():
        assert (root / file).read_text(encoding="utf-8") == text, f"Changed {file}"


def cases(root):
    verify(root)
    yield "build_project", {"rebuild": True, "timeout": 90000}

    def launch(name, line):
        src = f"src/sample/{name}.java"
        params = dict(filePath=src, line=line, temporary=True, enabled=True,
                      isLogMessage=False, isLogStack=False, isCaptureThreadDump=False,
                      suspendPolicy="ALL")
        yield "xdebug_set_breakpoints", {"breakpoints": [params]}
        yield "xdebug_start_debugger_session", dict(
            filePath=src, line=27 if name == "Watch" else 23,
            programArguments="Ada Beta", graceWaitMs=20000, timeout=60000)
        yield "xdebug_get_stack", {}

    def tree(**options):
        return "xdebug_get_frame_values", options

    def read(*path, **options):
        return "xdebug_get_value_by_path", dict(path=list(path), **options)

    def evaluate(code, **options):
        return "xdebug_evaluate_expression", dict(expression=code, **options)

    def control(action="STEP_OVER"):
        return "xdebug_control_session", {"action": action, "timeout": 15000}

    yield from launch("Watch", 19)
    yield tree()
    yield tree(depth=1)
    yield tree(frameIndex=1)
    yield tree(frameIndex=-1)
    yield tree(depth=-1)
    yield read()
    yield read("box")
    yield read("box", depth=1)
    yield read("box", "name", depth=1)
    yield read("box", "child")
    yield read("box", "count")
    yield read("box", "missing")
    yield read("box", "child", "count")
    yield read("args", "0")
    yield read("values", "1")
    yield read("values", "[1]")
    yield read("values[1]")
    yield read("values[i]")
    yield read("values", "5")
    yield read("args", "length")
    yield read("missing")
    yield evaluate("box.cells[i]")
    yield evaluate("calls")
    yield control()
    yield tree()
    yield control()
    yield tree()
    yield read("box.child.count")
    yield read("values[i + 1]")
    yield read("args[1]")
    yield read("args.length")
    yield read("values", depth=1)
    for code in ("", "   ", "noSuchVariable", "values[3]", "values[-1]", "values[4]",
                 "i / 0", 'i + "x"', "box.count", "box.child.child", "box.child.child.name"):
        yield evaluate(code)
    yield evaluate("box", depth=1)
    yield evaluate("values", depth=1)
    yield evaluate("args[1]", depth=1)
    for path, value in [(["missing"], "1"), (["box", "count"], "14"),
                        (["values", "2"], "8"), (["values[0]"], "2"),
                        (["box.count"], "7"), (["i"], "i + 1")]:
        yield "xdebug_set_variable", {"path": path, "newValue": value}
    yield tree()
    yield read("values[i + 1]")
    yield read("values", "0")
    yield read("box", "count")
    for code in ("i++", "i", "i = 1", "values[i] += 5", "box.count = values[i]",
                 "box.count++", "box.count", "calls"):
        yield evaluate(code)
    yield control()
    yield tree()
    yield control()
    yield tree()
    yield evaluate("calls")
    yield control("RESUME")
    yield from launch("Range", 9)
    yield tree()
    yield tree(depth=1)
    yield tree(frameIndex=20)
    yield read("this")
    yield read("field")
    yield read("this", "field")
    yield read("COUNT")
    yield read("a", "length")
    yield read("a[9]")
    yield read("a[2]")
    yield read("a", "[8]")
    yield read("a", "8", depth=1)
    for code in ("a[14]", "s", '"hello"', "false", "a[0] + a[1]", "field", "COUNT"):
        yield evaluate(code)
    for _ in range(11):
        yield control()
    yield tree()
    yield read("this.field")
    yield read("s.length()")
    yield control("RESUME")


def stable(value):
    """Replace generated ids only. Preserve object identity within a result."""
    aliases = {}

    def handle(match):
        token = match.group()
        return aliases.setdefault(token, f"@{len(aliases)}")

    def norm(x):
        if isinstance(x, str):
            return re.sub(r"@\d+(?=\})", handle, x)
        if isinstance(x, dict):
            # Servers serialize object keys in different orders. Visit the
            # same fields first so repeated handle relationships are testable.
            out = {k: norm(x[k]) for k in sorted(x)}
            for key in ("id", "breakpointId", "sessionId", "activeSessionId"):
                item = out.get(key)
                if isinstance(item, str) and re.fullmatch(r"(?:bp#)?\d+", item):
                    out[key] = aliases.setdefault(item, f"<id-{len(aliases)}>")
            for key in ("handle", "objectHandle", "typeHandle"):
                item = out.get(key)
                if not isinstance(item, str) or not re.search(r"@\d+$", item):
                    continue
                if key != 'typeHandle' and not re.fullmatch(r'@\d+', item):
                    continue
                out[key] = re.sub(r"@\d+$", handle, item)
                # Only labels derived from this handle are dynamic. Never
                # rewrite a field's actual value or an arbitrary user label.
                if out.get('label') == item:
                    out['label'] = out[key]
                elif (isinstance(out.get('fieldPath'), str)
                      and out.get('label') == item + '.' + out['fieldPath']):
                    out['label'] = out[key] + '.' + out['fieldPath']
            if isinstance(out.get("fullOutputPath"), str) and Path(out["fullOutputPath"]).is_absolute():
                out["fullOutputPath"] = "<log>"
            return out
        if isinstance(x, list):
            return [norm(v) for v in x]
        return x

    return norm(value)


def expressions(root):
    """Use a single suspended frame to keep object identities and state."""
    verify(root)
    yield "build_project", {"rebuild": True, "timeout": 90000}
    src = "src/sample/Watch.java"
    bp = dict(filePath=src, line=21, temporary=True, enabled=True,
              isLogMessage=False, isLogStack=False, isCaptureThreadDump=False,
              suspendPolicy="ALL")
    yield "xdebug_set_breakpoints", {"breakpoints": [bp]}
    yield "xdebug_start_debugger_session", dict(
        filePath=src, line=27, programArguments="Ada Beta",
        graceWaitMs=20000, timeout=60000)
    for code in (
        "new Object()", "new Box()", "new Watch.Box().name", "new Box().count",
        "new String(item)", 'new String("new")', "new String(args[1])",
        'new StringBuilder("a").append(3).toString()',
        "new StringBuilder().append(item).append(9).toString()",
        "new StringBuilder((CharSequence)item).length()",
        "new java.util.ArrayList<>()", "new java.util.ArrayList<String>().isEmpty()",
        "new int[]{2,4,6}", 'new String[]{item,"xxx"}', "new int[4]",
        "new Object[2]", "new int[i + 1].length", "new int[0]", "new long[]{1,2L}",
        "new int[2][3]", "new int[][]{{1},{2}}", "new int[2][]",
        "new int[2][3][1].length", "new int[][]{{2,4},{6}}[0][1]",
        "new Box[]{box, null}", "new Box[1]", "new Box[]{box}[0].name",
        "new String[]{null}", "new String(new char[]{65,66})",
        "new char[]{65,66}", "new boolean[]{true,false}", "values.clone()",
        "args.clone()", "args.clone()[1]", "values.length", 'args[0].equals("Ada")',
        "((Object) box) instanceof Box", "box instanceof Object", "null instanceof String",
        "(String) (Object) box", "(String)null", "((CharSequence)item).length()",
        "box instanceof java.lang.CharSequence", "item instanceof CharSequence",
        "args instanceof Object[]", "values instanceof Object[]", "values instanceof Cloneable",
        "values instanceof int[]", "args instanceof java.io.Serializable",
        "Integer.toString(i)", "String.valueOf(i)", 'Integer.parseInt("x")',
        'Integer.parseInt("x") + 1', "args[0].substring(99)", 'new Integer("bad")',
        "((String)args[0]).length()", "1 << 40", "String.class", "box.getClass().getSimpleName()",
        "String[].class", "int.class", "Box.class", "String.class.getName()",
        "Object.class.isInstance(args)", "Integer.valueOf(3)", "Integer.valueOf(3).intValue()",
        "Boolean.valueOf(true)", '"OK".charAt(0)', "(byte) 255", "(short) 65535",
        "(int) 3.99", "(int) (-1e35d)", "(char) 65", "(long) (1.0 / 0.0)",
        "Math.max(1,2L)", "Math.abs((short)-7)", "Math.max(1.5, 2)",
        'Integer.parseInt("1a",16)', 'item.startsWith("A")', "item.substring(1)",
        "String.valueOf(new char[]{65,66})", "String.valueOf((char) 65)",
        "String.valueOf((byte) 12)", 'item.contentEquals(new StringBuilder("Ada"))',
        "values[0] = Integer.parseInt(item.length() + \"\")", "box.count = new Box().count",
        "args[0] = new String(item)", "new Box().count++", "calls",
    ):
        yield "xdebug_evaluate_expression", {"expression": code}
    yield "xdebug_control_session", {"action": "RESUME", "timeout": 15000}
