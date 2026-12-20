package demo;
import java.util.Objects;
public final class Check {
    public static Object testPlain(Object x) { Objects.requireNonNull(x); return x; }
    public static Object testMsg(Object x) { Objects.requireNonNull(x,"x"); return x; }
    public static <T> T testParam(T x) { Objects.requireNonNull(x,"x"); return x; }
    public static <T> Class<T> testType(Class<T> x) { Objects.requireNonNull(x,"x"); return x; }
    public static <E extends Enum<E>> Class<E> testEnum(Class<E> x) { Objects.requireNonNull(x,"x"); return x; }
    public static <E extends Enum<E>> Class<E> testNone(Class<E> x) { return x; }
    public static String testString(String x) { Objects.requireNonNull(x,"x"); return x; }
    public static String testLength(String x) { x.length(); return x; }
    public static String testDirect(String x) { return Objects.requireNonNull(x); }
    public static void testVoid(Object x) { Objects.requireNonNull(x,"message"); }
}
