"""Java 8 fluent API result rules for assertion types, factories and annotations."""
from functools import partial

from . import discarded_chains, null_cases

API = 'org.assertj.core.api.'
LIBRARY = {
    'org/assertj/core/annotation/CheckReturnValue.java': """package org.assertj.core.annotation;
public @interface CheckReturnValue {}
""",
    'org/assertj/core/api/Assert.java': """package org.assertj.core.api;
public interface Assert<S extends Assert<S,T>,T> {
    S isNotNull();
    S isEqualTo(Object x);
}
""",
    'org/assertj/core/api/AbstractAssert.java': """package org.assertj.core.api;
public abstract class AbstractAssert<S extends AbstractAssert<S,T>,T> implements Assert<S,T> {
    public native S isNotNull();
    public native S isEqualTo(Object x);
    public native S work();
    @org.assertj.core.annotation.CheckReturnValue public native S as(String message);
}
""",
    'org/assertj/core/api/ObjectAssert.java': """package org.assertj.core.api;
public class ObjectAssert<T> extends AbstractAssert<ObjectAssert<T>,T> {
    public native ObjectAssert<T> concrete();
    @org.assertj.core.annotation.CheckReturnValue public native ObjectAssert<T> checked();
}
""",
    'org/assertj/core/api/Assertions.java': """package org.assertj.core.api;
public final class Assertions {
    public static native <T> ObjectAssert<T> assertThat(T s);
    public static native <T> ObjectAssert<T> make(T s);
    public static native ObjectAssert<String> direct(String s);
    public static native int value();
}
""",
    'org/assertj/core/api/Other.java': """package org.assertj.core.api;
public class Other {
    public static native <T> ObjectAssert<T> assertThat(T s);
    public static native <T> ObjectAssert<T> make(T s);
    public native Other work();
    public native Other isNotNull();
    public native int size();
}
""",
    'org/assertj/core/api/inner/More.java': """package org.assertj.core.api.inner;
public final class More {
    public native More work();
    public native int size();
}
""",
    'local/Another.java': """package local;
public final class Another {
    @org.assertj.core.annotation.CheckReturnValue public native Another work();
}
""",
}
BODIES = {}
for prefix, owner in [('Entry', 'Assertions'), ('Other', 'Other')]:
    for method in ('assertThat', 'make'):
        name = prefix + method.capitalize()
        base = f'{API}{owner}.{method}(args[0])'
        BODIES[name] = base
        for terminal in ('isNotNull()', 'isEqualTo("x")', 'as("msg")', 'work()', 'concrete()', 'checked()'):
            BODIES[name + terminal.split('(')[0].capitalize()] = base + '.' + terminal
BODIES.update({
    'Factory': API + 'Assertions.direct("x")',
    'Number': API + 'Assertions.value()',
    'Unrelated': 'new ' + API + 'Other().isNotNull()',
    'OtherNumber': 'new ' + API + 'Other().size()',
    'OtherWork': 'new ' + API + 'Other().work()',
    'Nested': 'new ' + API + 'inner.More().work()',
    'NestedNumber': 'new ' + API + 'inner.More().size()',
    'Checked': 'new local.Another().work()',
})

extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
