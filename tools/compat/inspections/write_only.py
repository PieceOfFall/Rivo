"""Java 8 effects on discarded, shared and freshly constructed receivers."""
from functools import partial

from . import discarded_chains, null_cases

LIBRARY = {
    'effect/Changes.java': """package effect;
public final class Changes {
    private int value;
    private static int state;
    private volatile int current;
    public Changes() {}
    public int next() { return value++; }
    public int reset() { value=0; return 0; }
    public void set(int n) { this.value=n; }
    public void inc() { value++; }
    public void increment() { this.value+=1; }
    public void add(int n) { value+=n; }
    public int publish() { return current++; }
    public int global() { return ++state; }
    public int both() { state++;return ++value; }
    public int other(Changes that) { return that.value++; }
    public int write(int[] a) { return a[0]++; }
    public int show() { System.out.println(value);return ++value; }
    public Changes step() { ++value;return this; }
    public Changes identity() { return this; }
    public int read() { return value; }
    public static native Changes make();
}
""",
}
BODIES = {
    'Ignored': 'new effect.Changes()',
    'Use': 'System.out.println(new effect.Changes().next())',
    'Reused': 'effect.Changes x=new effect.Changes();x.next();System.out.println(x.read())',
    'Shared': 'effect.Changes.make().next()',
    'Local': 'effect.Changes x=new effect.Changes();x.next()',
    'LocalChain': 'effect.Changes x=new effect.Changes();x.next();x.inc()',
    'LocalEscape': 'effect.Changes x=new effect.Changes();x.next();System.out.println(x)',
    'Suppressed': '//noinspection WriteOnlyObject\nnew effect.Changes().next()',
    'InsideVoid': 'Runnable r=()->new effect.Changes().next();r.run()',
    'InsideInt': 'java.util.function.IntSupplier s=()->new effect.Changes().next();s.getAsInt()',
    'ExternalEffect': 'new java.io.File(args[0]).delete()',
    'Boolean': 'new java.util.concurrent.atomic.AtomicBoolean().set(true)',
    'Number': 'new java.util.concurrent.atomic.AtomicInteger().incrementAndGet()',
    'Thread': 'new java.lang.Thread(()->System.out.println(1)).start()',
    'AppendUsed': 'System.out.println(new StringBuilder().append(args[0]))',
    'AppendLocal': 'StringBuilder b=new StringBuilder();b.append("a")',
    'AppendRead': 'StringBuilder b=new StringBuilder();b.append("a");System.out.println(b)',
    'MapLocal': 'java.util.Map<String,String> m=new java.util.HashMap<>();m.put("a","b")',
    'MapRead': 'java.util.Map<String,String> m=new java.util.HashMap<>();m.put("a","b");System.out.println(m)',
}
for prefix, new, methods in [
        ('User', 'effect.Changes()', ['next()', 'reset()', 'set(1)', 'inc()', 'increment()', 'add(1)',
         'publish()', 'global()', 'both()', 'other(effect.Changes.make())', 'write(new int[1])', 'show()',
         'step()', 'identity()', 'read()', 'step().step()', 'step().read()']),
        ('Text', 'StringBuilder()', ['append(args[0])', 'append(args[0]).append("b")', 'append("c").toString()',
         'insert(0,1)', 'deleteCharAt(0)', 'setLength(1)', 'ensureCapacity(2)', 'reverse()', 'indexOf("q")']),
        ('Sync', 'StringBuffer()', ['append(1)', 'reverse()', 'delete(1,2)']),
        ('List', 'java.util.ArrayList<String>()', ['add("x")', 'remove("x")', 'clear()', 'set(0,"x")',
         'sort(null)', 'addAll(java.util.Arrays.asList(args))', 'forEach(System.out::print)']),
        ('Set', 'java.util.HashSet<String>()', ['add("x")', 'clear()']),
        ('Map', 'java.util.HashMap<String,String>()', ['put("a","b")', 'putIfAbsent("a","b")', 'remove("a")',
         'replace("a","b")', 'clear()', 'compute("a",(k,v)->v)', 'forEach((k,v)->System.out.println(k))'])]:
    for method in methods:
        key = prefix + ''.join(part.split('(')[0].capitalize() for part in method.split(').'))
        assert key not in BODIES, key
        BODIES[key] = 'new ' + new + '.' + method

extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=discarded_chains.sources)
