package org.junit.jupiter.api;

public final class Assertions {
    private Assertions() {}
    public static native void assertNotNull(Object value);
    public static native void assertNull(Object value);
    public static native void assertTrue(boolean value);
    public static native void assertFalse(boolean value);
}
