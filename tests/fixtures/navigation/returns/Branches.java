package reference;

import java.util.stream.IntStream;

public final class Branches {
    public Branches current() { return this; }
    public Class<?> type() { return Branches.class; }
    public static IntStream buildStream(final int... values) {
        return values == null ? IntStream.empty() : IntStream.of(values);
    }
    public static String different(boolean b, String a, String z) {
        return b ? a.trim() : z.strip();
    }
    public static String same(boolean b, String a, String z) {
        return b ? a.trim() : z.trim();
    }
    public static String mixed(boolean b, String a) {
        return b ? a.trim() : "fixed";
    }
    public static String nullable(boolean b, String a) {
        return b ? a.trim() : null;
    }
    public static String disjoint(boolean b, String a, String z) {
        if (b) return a.trim();
        return z.strip();
    }
    public static String writes(boolean b, String a, String z) {
        String value;
        if (b) value = a.trim();
        else value = z.strip();
        return value;
    }
    public static Object uncertain(boolean b, Object a) {
        if (b) return null;
        return a;
    }
    public static Branches cast(Branches b) {
        return (Branches) b;
    }
}
