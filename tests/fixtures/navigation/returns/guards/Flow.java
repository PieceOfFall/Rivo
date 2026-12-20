package tester;
import java.util.*;
import java.util.regex.Pattern;
public final class Flow {
    private int field;
    private static String helper() { return "ok"; }
    private static Object change(Flow x) { return ++x.field; }
    private static Set<String> identity(Set<String> x) { return x; }
    private static Set<String> create(Set<String> x) { fieldStatic++; return x; }
    static int fieldStatic;
    public static Object testString() { return helper(); }
    public static String testPlain() { return helper(); }
    public static Object testStringSDK(int i) { return String.valueOf(i); }
    public static CharSequence testStringInterface(int i) { return Integer.toHexString(i); }
    public Object testStringInstance(String a) { return a.trim(); }
    public Object testObjectOf(String s) { return Pattern.compile(s); }
    public Pattern testPattern(String s) { return Pattern.compile(s); }
    public List<String> testMany() { return List.of("a", "b"); }
    public List<String> testNoElements() { return List.of(); }
    public Set<String> testVararg() { return Set.of("1","2","3","4","5","6","7","8","9","0","a"); }
    public Collection<String> testView(Collection<String> s) { return Collections.unmodifiableCollection(s); }
    public Collection<String> testViewOrNull(Collection<String> s) { return s==null ? null : Collections.unmodifiableCollection(s); }
    public Collection<String> testBoth(Collection<String> s, Collection<String> t) { return s==null ? Collections.unmodifiableCollection(t) : Collections.unmodifiableCollection(s); }
    public Collection<String> testOther(Collection<String> s) { return s==null ? Collections.emptyList() : Collections.unmodifiableCollection(s); }
    public Collection<String> testMerged(Collection<String> s, boolean f) { return f ? s : Collections.unmodifiableCollection(s); }
    public List<String> testViewLocal(List<String> values) { List<String> view = Collections.unmodifiableList(values); return view; }
    public List<String> testCopyLocal(List<String> values) { List<String> view = List.copyOf(values); return view; }
    public Iterable<String> testCopyOrNew(List<String> values,boolean f) { return f ? new ArrayList<>() : List.copyOf(values); }
    public Object testInt(int i) { return Integer.valueOf(i); }
    public Object testNullable(boolean f) { return f ? testString() : null; }
    public Object testSide() { Object o=change(this);return new Object(); }
    public Object testNoSide() { Object o=helper();return new Object(); }
    public Object testField() { int x=field++;return new Object(); }
    public Object testAllocation() { Object o = new Object();return new Object(); }
    public Object testUnresolved() { Object o = unresolved(); return new Object(); }
    public Object testMutated() { field++;return new Object(); }
    public Object testInitBeforeIf(boolean b) { Object o=change(this);if (!b) throw new RuntimeException(); return new Object(); }
    public Object testInitAfterIf(boolean b) { if (!b) throw new RuntimeException();Object o=change(this); return new Object(); }
    public Set<String> testPure(Set<String> a, boolean b) { Set<String> s = b ? identity(a) : a;return new HashSet<>(s); }
    public Set<String> testImpure(Set<String> a, boolean b) { Set<String> s = b ? create(a) : a;return new HashSet<>(s); }
    public Set<String> testUnrelated(Set<String> a) { Set<String> s = create(a);return new HashSet<>(); }
    public Object testRunnable() { return new Runnable() { public void run(){field++;} }; }
    public Object testInner() { return new Object() { int x=0; }; }
    public Object testInnerInit() { return new Object() { int x=field++; }; }
    public Object testInnerBlock() { return new Object() { {field++;} }; }
    public Object testAnonImplements() { return new Comparator<String>() { public int compare(String a, String b){ return 0; } }; }
    public Object testAnonExtends() { return new TimerTask() { public void run(){} }; }
    public Object testArrayList() { return new ArrayList<>() {}; }
    public Object testAnonList(List<String> l) { return new ArrayList<>(l) {}; }
    public Object testPlainList(List<String> l) { return new ArrayList<>(l); }
    public String testParam(String a) {return java.util.Objects.requireNonNull(a);}
    public static String testIf() {return java.util.Objects.requireNonNull("ok");}
    public Flow testReceiver(Flow f) {return f.testThis();}
    public Flow testExplicit() {return this.testThis();}
    public Flow testImplicit() {return testThis();}
    public Flow testThis() {return this;}
    public Flow testNew() {return new Flow().testThis();}
}
