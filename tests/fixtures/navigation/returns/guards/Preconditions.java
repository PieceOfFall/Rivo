package com.google.common.base;
public final class Preconditions {
    private static int field;
    public static void checkState(boolean condition, String message, int arg) { field++; }
    public static void checkState(boolean condition) {}
    public static void checkState() { field++; }
    public void checkState(boolean condition, Object value) { field++; }
    public static void checkArgument(boolean condition, Object... args) { field++; }
    public static <T> T checkNotNull(T x) { return x; }
    public static Object checkNotNull(Object x, String message, Object... args) { field++; return x; }
    public static Object checkNotNull(Object x, String message) { return new Object(); }
    public Object checkNotNull(Object x, int size) { return x; }
    public static void checkNotNull(int x) { field++; }
    public static void checkOther(boolean condition) {field++;}
    public static void testCall(boolean ok) { checkState(ok); }
    public static Object testNonNull(Object x) { return checkNotNull(x); }
}
