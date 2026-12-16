package org.assertj.core.api;

public class ObjectAssert<T> {
    public native ObjectAssert<T> isNotNull();
    public native void isNull();
    public native ObjectAssert<T> isEqualTo(Object other);
    public native ObjectAssert<T> as(String message, Object... args);
    public native ObjectAssert<T> describedAs(String message, Object... args);
}
