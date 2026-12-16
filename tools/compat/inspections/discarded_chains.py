"""Java 8 fluent result use with native declarations, source and side effects."""
from functools import partial
from pathlib import Path

from . import null_cases, parameter_cases

ASSERTIONS = "org/assertj/core/api/"
LIBRARY = {
    ASSERTIONS + file: parameter_cases.LIBRARY[ASSERTIONS + file]
    for file in ("Assertions.java", "ObjectAssert.java")
}
LIBRARY.update({
    "local/ObjectAssert.java": """package local;
public class ObjectAssert<T> {
    public native ObjectAssert<T> isNotNull();
    public native ObjectAssert<T> isEqualTo(Object other);
    public native ObjectAssert<T> process();
    public native int size();
    public native void flush();
}
""",
    "local/Builder.java": """package local;
public final class Builder {
    private int size;
    public int getSize() { return size; }
    public int size() { return size; }
    public int next() { return ++size; }
    public int constant() { return 1; }
    public Builder isNotNull() { return this; }
    public Builder chain() { return this; }
    public Builder append(String s) { size += s.length(); return this; }
    public String pure(String s) { return s; }
}
""",
    "local/Factory.java": """package local;
public final class Factory {
    public static native <T> ObjectAssert<T> assertThat(T value);
    public static native <T> ObjectAssert<T> wrap(T value);
    public static native Builder builder();
    public static native String read();
    public static native int size();
}
""",
})
ASSERT = "org.assertj.core.api.Assertions.assertThat(args[0])"
BODIES = {
    "FluentBase": ASSERT,
    "FluentNotNull": ASSERT + ".isNotNull()",
    "FluentEquality": ASSERT + ".isEqualTo(args[1])",
    "FluentNull": ASSERT + ".isNull()",
    "FluentMessage": ASSERT + '.as("value")',
    "FluentDescribe": ASSERT + '.describedAs("value")',
    "FluentEnd": ASSERT + '.as("value").isNotNull()',
    "FluentAssigned": "org.assertj.core.api.ObjectAssert<String> a = " + ASSERT + "; a.isNotNull()",
    "FluentCreated": "new org.assertj.core.api.ObjectAssert<String>().isNotNull()",
    "FluentSuppressed": '//noinspection ResultOfMethodCallIgnored' + "\n" + ASSERT + ".isNotNull()",
    "LocalAssertion": "local.Factory.assertThat(args[0]).isNotNull()",
    "LocalEquality": "local.Factory.assertThat(args[0]).isEqualTo(args[1])",
    "LocalCreated": "new local.ObjectAssert<String>().isNotNull()",
    "LocalWrap": "local.Factory.wrap(args[0]).isNotNull()",
    "LocalProcess": "local.Factory.wrap(args[0]).process()",
    "LocalSize": "local.Factory.wrap(args[0]).size()",
    "LocalFlush": "local.Factory.wrap(args[0]).flush()",
    "NativeSize": "local.Factory.size()",
    "NativeString": "local.Factory.read()",
    "NativeBuilder": "local.Factory.builder()",
}
for method in ("getSize()", "size()", "next()", "constant()", "isNotNull()", "chain()",
               "append(args[0])", "pure(args[0])"):
    key = method.split("(")[0].capitalize()
    BODIES["New" + key] = "new local.Builder()." + method
    BODIES["Via" + key] = "local.Factory.builder()." + method


def sources(bodies):
    for name, stmt in bodies.items():
        stmt = stmt.replace("\n", "\n        ")
        yield Path("src/discarded") / (name + ".java"), f"""package discarded;
public class {name} {{
    public static void main(String[] args) {{
        {stmt};
    }}
}}
"""


extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=sources)
