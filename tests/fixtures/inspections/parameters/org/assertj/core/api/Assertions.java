package org.assertj.core.api;

public final class Assertions {
    private Assertions() {}
    public static native <T> ObjectAssert<T> assertThat(T value);
}
