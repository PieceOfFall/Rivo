"""Isolate getMethod and getDeclaredMethod from actual Java invocations."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/binding/Lookups.java")
SOURCE = """package binding;
import java.lang.reflect.Method;
import static java.lang.Integer.TYPE;
class Parent<T> {
    public void inherited() {}
    public void erased(T value) {}
    public void replaced() {}
}
class Target extends Parent<String> {
    public void exists() {}
    private void hidden() {}
    void restricted() {}
    public void takes(int n) {}
    public void words(String... data) {}
    public void replaced() {}
    public static void utility() {}
}
class Lookups {
    static final String NAME = "exists";
    Method base() throws Exception { return Target.class.getMethod("inherited"); }
    Method baseDeclared() throws Exception { return Target.class.getDeclaredMethod("inherited"); }
    Method generic() throws Exception { return Target.class.getMethod("erased", Object.class); }
    Method specialization() throws Exception { return Target.class.getMethod("erased", String.class); }
    Method virtual() throws Exception { return Target.class.getMethod("replaced"); }
    Method old() throws Exception { return Parent.class.getMethod("replaced"); }
    Method declared() throws Exception { return Target.class.getDeclaredMethod("exists"); }
    Method pub() throws Exception { return Target.class.getMethod("exists"); }
    Method none() throws Exception { return Target.class.getMethod("exists", new Class[0]); }
    Method empty() throws Exception { return Target.class.getMethod("exists", new Class<?>[0]); }
    Method missing() throws Exception { return Target.class.getMethod("exists", (Class<?>[])null); }
    Method array(Class<?>[] types) throws Exception { return Target.class.getMethod("exists", types); }
    Method variable() throws Exception { return Target.class.getMethod(NAME); }
    Method concat() throws Exception { return Target.class.getMethod("ex" + "ists"); }
    Method builtin() throws Exception { return Class.forName("binding.Target").getMethod("exists"); }
    Method capture() throws Exception { Class<?> t = Target.class; return t.getMethod("exists"); }
    Method qualified() throws Exception { return binding.Target.class.getMethod("exists"); }
    Method local() throws Exception { return Target.class.getDeclaredMethod("hidden"); }
    Method denied() throws Exception { return Target.class.getMethod("hidden"); }
    Method pkg() throws Exception { return Target.class.getDeclaredMethod("restricted"); }
    Method pack() throws Exception { return Target.class.getMethod("restricted"); }
    Method intAlias() throws Exception { return Target.class.getMethod("takes", TYPE); }
    Method prim() throws Exception { return Target.class.getMethod("takes", int.class); }
    Method primDeclared() throws Exception { return Target.class.getDeclaredMethod("takes", int.class); }
    Method wrong() throws Exception { return Target.class.getMethod("takes", Integer.class); }
    Method arrayOfStrings() throws Exception { return Target.class.getMethod("words", String[].class); }
    Method eachString() throws Exception { return Target.class.getMethod("words", String.class); }
    Method staticDeclared() throws Exception { return Target.class.getDeclaredMethod("utility"); }
    Method staticCall() throws Exception { return Target.class.getMethod("utility"); }
}
"""


def extend(root):
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for name in ["Parent.inherited", "Parent.erased", "Parent.replaced", "Target.replaced",
                 "Target.exists", "Target.hidden", "Target.restricted", "Target.takes",
                 "Target.words", "Target.utility"]:
        yield ask("binding." + name, 1, "INCOMING_CALLS")
    for name in ["pub", "declared", "none", "variable", "qualified", "staticDeclared"]:
        yield ask("binding.Lookups." + name, 1)
