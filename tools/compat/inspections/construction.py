"""Java 8 constructor reachability, method contracts and typed SDK fields."""
from functools import partial
from pathlib import Path

from . import null_cases


LIBRARY = {
    'bins/Worker.java': 'package bins; public interface Worker { int apply(String name); }',
    'bins/External.java': 'package bins; public class External { public External() {} }',
    'bins/Factory.java': '''package bins;
public class Factory {
    public static <T> T make(Class<T> type) throws Exception {
        return type.getDeclaredConstructor().newInstance();
    }
}
''',
    'javax/inject/Inject.java': 'package javax.inject; public @interface Inject {}',
}

BODIES = {}
for visibility, modifier in [('Private', 'private '), ('Package', ''), ('Public', 'public '),
                             ('Protected', 'protected ')]:
    for kind, arguments, body in [('Empty', '', ''), ('Work', '', 'System.out.print("ok");'),
                                  ('Argument', 'int mode', 'System.out.print(mode);')]:
        name = visibility + kind
        BODIES[name] = f'{modifier}{name}({arguments}) {{ {body} }}'

BODIES.update({
    'PathThis': 'public PathThis() { this(4); } public PathThis(int n) { System.out.print(n); }',
    'PathSuper': 'public PathSuper(int n) { System.out.print(n); }',
    'PathImplicit': 'public PathImplicit() { System.out.print("ok"); }',
    'PathChained': 'public PathChained() { this(1); } public PathChained(int n) { System.out.print(n); }',
    'PathSibling': 'public PathSibling() { System.out.print("ok"); } public PathSibling(int n) { System.out.print(n); }',
    'PathProtected': 'protected PathProtected() { System.out.print("ok"); }',
    'MixedPrivate': 'private MixedPrivate(int n) { System.out.print(n); } public MixedPrivate() {}',
    'OnlyType': 'public OnlyType(String name) { System.out.print(name); }',
    'OnlyClassLiteral': 'public OnlyClassLiteral() { System.out.print("ok"); }',
    'ClassFactory': 'public ClassFactory() { System.out.print("ok"); }',
    'CtorFactory': 'public CtorFactory(int n) { System.out.print(n); }',
    'ClassName': 'public ClassName() { System.out.print("ok"); }',
    'NewReference': 'public NewReference(int n) { System.out.print(n); } public NewReference() { this(3); }',
    'GenericRef': 'public GenericRef(T value) { System.out.print(value); }',
    'OverloadRef': 'public OverloadRef(String s) { System.out.print(s); } public OverloadRef(int n) { System.out.print(n); }',
    'Injected': '@javax.inject.Inject public Injected(String url) { System.out.print(url); }',
    'AnnotatedType': 'public AnnotatedType(int code) { System.out.print(code); }',
    'Outer': 'public Outer() { System.out.print("ok"); } static class Nested { public Nested(int id) {} }',
    'Bean': 'public Bean() { System.out.print("ok"); } public int getId(){return 1;}',
    'Wired': 'public Wired() {System.out.print("ok");} @Override public int apply(String name) {return 1;}',
    'Implements': 'public int apply(String name) {return 2;}',
    'AbstractContract': 'public abstract int translate(int input); public AbstractContract(String key) {}',
    'Plugin': '@Override public void run() {}',
    'OwnObject': 'public boolean equals(Object o) {return false;} public int hashCode() {return 31;}',
    'OwnOverride': '@Override public boolean equals(Object o) {return false;}',
    'OnlyParams': 'public void start(String ignored, String unused, int ignoredCount, String unusedValue) {}',
    'MainCallable': 'public static void main(String[] args) {System.out.print(args[0]);} public MainCallable(String label) {}',
    'SuppressedType': 'public SuppressedType(int id) {} public void perform(int arg) {}',
    'CustomType': 'public void present(int unused) {}',
    'CustomMethod': '@Deprecated public void retire(int unused) {}',
    'PrintFields': 'private void print(String x) {System.out.print(x);} public static void main(String[] args) {System.err.print("yes");}',
    'QualifiedField': 'public static void main(String[] args) {java.lang.System.out.print(args);}',
})

HEADERS = {
    'GenericRef': 'class GenericRef<T>',
    'Wired': 'class Wired implements bins.Worker',
    'Implements': 'class Implements implements bins.Worker',
    'AbstractContract': 'abstract class AbstractContract',
    'Plugin': 'class Plugin implements Runnable',
}
ANNOTATIONS = {'AnnotatedType': '@Deprecated ', 'SuppressedType': '@SuppressWarnings("unused") ',
               'CustomType': '@SuppressWarnings("deprecation") '}
LIBRARY['discarded/Assembly.java'] = '''package discarded;
import java.util.function.*;
class Derived extends PathSuper { Derived() {super(2);} }
class Inherits extends PathImplicit {}
class Children extends PathChained {}
class Visible extends PathProtected {}
class Assembly {
    static void install(OnlyType p) throws Exception {
        System.out.print(p);
        System.out.print(OnlyClassLiteral.class);
        bins.Factory.make(ClassFactory.class);
        CtorFactory.class.getConstructor(int.class).newInstance(1);
        Class.forName("discarded.ClassName");
        new PathSibling(3);
        Supplier<NewReference> s = NewReference::new;
        Function<String, GenericRef<String>> g = GenericRef<String>::new;
        IntFunction<OverloadRef> f = OverloadRef::new;
        System.out.print(s.get());
        System.out.print(g.apply("ok"));
        System.out.print(f.apply(2));
    }
}
'''


def sources(bodies):
    for name, body in bodies.items():
        head = HEADERS.get(name, 'class ' + name)
        annotation = ANNOTATIONS.get(name, '')
        yield Path('src/discarded') / (name + '.java'), f"""package discarded;
{annotation}public {head} {{
    {body}
}}
"""


extend = partial(null_cases.extend, bodies=BODIES, library=LIBRARY, generate=sources)
cases = partial(null_cases.cases, bodies=BODIES, library=LIBRARY, generate=sources)
