package org.apache.commons.lang3;
public final class Validate {
    private static int field;
    public static void isTrue(boolean condition, String message) { field++; }
    public void state(boolean condition) { field++; }
    public static void state() { field++; }
    public static Object notNull(Object x) { return x; }
    public static void notNull(Object x, String message) { field++; }
    public static Object testRequire(Object x) { java.util.Objects.requireNonNull(x); return x; }
}
