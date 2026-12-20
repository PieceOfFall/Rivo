package reference;
import java.util.*;
public final class Purity {
    int number;
    int[] items;
    volatile int changing;
    static int shared;
    public int testRead() { return number; }
    public int testReadVolatile() { return changing; }
    public void testWrite(int x) { number=x; }
    public void testVoid() {}
    public int testChange() { return ++number; }
    public int testStatic() { return ++shared; }
    public int testElement() { return ++items[0]; }
    public int testParameter(int[] args) { return ++args[0]; }
    public int testRebound(int x) { return ++x; }
    public int testLocalArray() { int[] a=new int[1]; return ++a[0]; }
    public String testFail(int i) { throw new UnsupportedOperationException(); }
    public String testFailMessage(int i) { throw new IllegalArgumentException("bad"); }
    public static void testConditional(boolean b) { if (!b) throw new IllegalStateException(); }
    public static int testAbs(int x) { return Math.abs(x); }
    public String testText(String x) { return x.trim(); }
    public static Object testObject() { return new Object(); }
    public static List<String> testList() { return new ArrayList<>(); }
    public static String testWithNull(String x) { return Objects.requireNonNull(x); }
    public static String testWithNullCheck(String x) { if (x == null) throw new NullPointerException(); return x; }
    public static String testIgnoredCall(String x) { x.trim(); return x; }
    public static int testDelegate(int x) { return helper(x); }
    public static int testRecursive(int x) { return x == 0 ? 1 : x * testRecursive(x - 1); }
    public static int testTwo(int x) { return Math.abs(x) + Math.abs(x); }
    private static int helper(int x) { return x+1; }
}
