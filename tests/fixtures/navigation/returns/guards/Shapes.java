package tester;
import java.util.*;
public final class Shapes {
    int state;
    public Map<String,String> testView(Map<String,String> values) { return Collections.unmodifiableMap(values); }
    public List<String> testViewList(List<String> values) { return Collections.unmodifiableList(values); }
    public List<String> testSnapshot(List<String> values) { return List.copyOf(values); }
    public List<String> testEmpty() { return Collections.emptyList(); }
    public List<String> testOf() { return List.of("hello"); }
    public List<String> testMutable(List<String> values) { return new ArrayList<>(values); }
    public List<String> testDelegate(List<String> values) { return testViewList(values); }
    public List<String> testMixed(List<String> values, boolean flag) { return flag ? List.of() : Collections.unmodifiableList(values); }
    public List<String> testMixedNew(List<String> values, boolean flag) { return flag ? new ArrayList<>() : Collections.unmodifiableList(values); }
    public List<String> testMaybe(List<String> values, boolean flag) { return flag ? null : Collections.unmodifiableList(values); }
    public List<String> testOwn(List<String> values) { return own(values); }
    private List<String> own(List<String> values) { return values; }
    public List<String> testBefore(List<String> values) { state++; return new ArrayList<>(values); }
    public List<String> testAfter(List<String> values) { int n = values.size(); return new ArrayList<>(values); }
    public List<String> testAfterConst(List<String> values) { int n = 0; return new ArrayList<>(values); }
    public List<String> testAfterLocal(List<String> values) { List<String> local = values; return new ArrayList<>(local); }
    public List<String> testConditional(List<String> v, boolean ok) { List<String> l= ok ? v : Collections.emptyList(); return new ArrayList<>(l); }
    public List<String> testAfterCall(List<String> v) { v.clear(); return new ArrayList<>(); }
    public Object testRunnable() { return new Runnable(){ public void run(){} }; }
    public Object testObject() { return new Object(); }
    public Shapes testDirect() {return this;}
    public Shapes testForward() {return testDirect();}
    public Shapes testForwardStatic() {return modify(3);}
    public Shapes testForwardParam(int n) {return modify(n);}
    private Shapes modify(int n) {state=n;return this;}
    public static <T extends CharSequence> T testRequire(final T x, int n, String message) { Objects.requireNonNull(x, "x"); if (n<0 || n>=x.length()) throw new IndexOutOfBoundsException(message); return x; }
    public static <T> T testParam(T x) {if (x == null) throw new NullPointerException(); return x;}
}
