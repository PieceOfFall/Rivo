package org.springframework.util;

import java.util.function.Supplier;
import org.springframework.lang.Contract;

// Minimal overloads used by the source-resolution probes.
public final class Assert {
    private Assert() {}

    @Contract("false, _ -> fail")
    public static native void state(boolean condition, String message);
    @Contract("false, _ -> fail")
    public static native void state(boolean condition, Supplier<String> message);

    @Contract("null, _ -> fail")
    public static native void notNull(Object value, String message);
    @Contract("null, _ -> fail")
    public static native void notNull(Object value, Supplier<String> message);

    @Contract("null -> fail")
    public static native void notNull(Object value);
}
