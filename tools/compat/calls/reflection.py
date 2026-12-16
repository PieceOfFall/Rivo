"""IDEA Java 8 reflection calls, class literals and overload selection."""
from pathlib import Path

from .constructor_origins import ask

FILE = Path("src/reflections/Lookup.java")
SOURCE = """package reflections;
import java.lang.reflect.Method;

class Service {
    public void work() {}
    public void work(int n) {}
    public void work(String value) {}
    public void work(String value, int n) {}
    public void work(String[] values) {}
    private void local() {}
    public static int count() { return 1; }
}
class Worker extends Service {}
class Another { public void work() {} }
class Lookup {
    static final String NAME = "work";
    static {
        try { Service.class.getDeclaredMethod("local"); }
        catch (Exception ignored) {}
    }
    Method none() throws Exception { return Service.class.getMethod("work"); }
    Method empty() throws Exception { return Service.class.getMethod("work", new Class<?>[] {}); }
    Method one() throws Exception { return Service.class.getMethod("work", Integer.TYPE); }
    Method integer() throws Exception { return Service.class.getMethod("work", int.class); }
    Method text() throws Exception { return Service.class.getMethod("work", String.class); }
    Method pair() throws Exception {
        return Service.class.getMethod("work", new Class[] {String.class, int.class});
    }
    Method strings() throws Exception { return Service.class.getMethod("work", String[].class); }
    Method privateMethod() throws Exception { return Service.class.getDeclaredMethod("local"); }
    Method inaccessible() throws Exception { return Service.class.getMethod("local"); }
    Method viaSubclass() throws Exception { return Worker.class.getMethod("work"); }
    Method wrongClass() throws Exception { return Worker.class.getDeclaredMethod("work"); }
    Method independent() throws Exception { return Another.class.getMethod("work"); }
    Method constant() throws Exception { return Service.class.getMethod(NAME); }
    Method unknown(String s) throws Exception { return Service.class.getMethod(s); }
    Method onRuntimeType(Class<?> owner) throws Exception { return owner.getMethod("work"); }
    Method wrongType() throws Exception { return Service.class.getMethod("work", boolean.class); }
    Method staticMethod() throws Exception { return Service.class.getMethod("count"); }
    void repeated() throws Exception { Service.class.getMethod("work"); Service.class.getMethod("work"); }
    void execute() throws Exception { Service.class.getMethod("work").invoke(new Service()); }
    void direct(Service s) { s.work(); }
}
"""


def extend(root):
    (root / FILE).parent.mkdir()
    (root / FILE).write_text(SOURCE, encoding="utf-8")


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    for name in ["Service.work()", "Service.work(int)", "Service.work(String)",
                 "Service.work(String, int)", "Service.work(String[])",
                 "Service.local", "Service.count", "Another.work"]:
        for depth in [1, 2]:
            yield ask("reflections." + name, depth, "INCOMING_CALLS")
    for name in ["none", "empty", "one", "integer", "text", "pair", "strings",
                 "privateMethod", "inaccessible", "viaSubclass", "wrongClass", "independent",
                 "constant", "unknown", "onRuntimeType", "wrongType", "staticMethod",
                 "repeated", "execute", "direct"]:
        yield ask("reflections.Lookup." + name, 1)
