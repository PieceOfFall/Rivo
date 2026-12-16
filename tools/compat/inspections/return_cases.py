"""Java 8 discarded calls across source files, API stubs and side effects."""
from functools import partial

from . import discarded_chains, null_cases

LIBRARY = {
    'lib/State.java': """package lib;
public final class State {
    private int n;
    private volatile int current;
    public int field() { return n; }
    public int self() { return this.n; }
    public int status() { return current; }
    public synchronized int locked() { return n; }
    public Object none() { return null; }
    public String text() { return "value"; }
    public int count() { return 2; }
    public int fixed() { return 1+2; }
    public boolean ready() { return true; }
    public int cost() { return n*2; }
    public State same() { return this; }
    public int total(int k) { return n+k; }
    public int pass(int v) { return v; }
    public int plus() { return ++n; }
    public int clear() { n=0; return 1; }
    public static int stat() { return 42; }
    public static native State load();
}
""",
    'lib/Virtual.java': """package lib;
public class Virtual {
    private int n;
    public int field() { return n; }
    public int constant() { return 1; }
    public final int sealedGetter() { return n; }
    public static native Virtual load();
}
""",
}
BODIES = {}
for method in ('field()', 'self()', 'status()', 'locked()', 'none()', 'text()', 'count()',
               'fixed()', 'ready()', 'cost()', 'same()', 'total(2)', 'pass(3)', 'plus()', 'clear()'):
    BODIES['State' + method.split('(')[0].capitalize()] = 'lib.State.load().' + method
BODIES['StateStatic'] = 'lib.State.stat()'
for prefix, receiver in [('New', 'new lib.Virtual()'), ('Load', 'lib.Virtual.load()')]:
    for method in ('field()', 'constant()', 'sealedGetter()'):
        BODIES[prefix + method.split('(')[0].capitalize()] = receiver + '.' + method
for package, name in [
        ('org.assertj.core.api', 'ObjectAssert'), ('org.assertj.core.api', 'StringAssert'),
        ('org.assertj.core.api', 'AbstractAssert'), ('org.assertj.core.api', 'Assertions'),
        ('org.assertj.core.api', 'Builder'), ('org.assertj.core.util', 'AlternateAssert'),
        ('org.assertj', 'OtherAssert'), ('example', 'SampleAssert')]:
    library = package.replace('.', '/') + '/' + name + '.java'
    LIBRARY[library] = f"""package {package};
public class {name} {{
    private int n;
    public native {name} isNotNull();
    public native {name} work();
    public native int size();
    public native String asText();
    public {name} same() {{return this;}}
    public {name} effect() {{n++; return this;}}
    public static native {name} create();
}}
"""
    for method in ('isNotNull()', 'work()', 'size()', 'asText()', 'same()', 'effect()'):
        BODIES[name + method.split('(')[0].capitalize()] = f'{package}.{name}.create().{method}'
    BODIES[name + 'Factory'] = f'{package}.{name}.create()'


extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
