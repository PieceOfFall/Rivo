package api;

import org.jspecify.annotations.NonNull;
import org.jspecify.annotations.Nullable;

public final class Arrays {
    private Arrays() {}

    public static native @Nullable String[] elements();
    public static native String @Nullable [] array();
    public static native String @NonNull [] required();
    public static native String [] @Nullable [] rows();
    public static native @Nullable String[][] cells();
    public static native void accept(String @NonNull [] a);
    public static native void onlyComponents(@NonNull String[] a);
    public static native java.util.List<@Nullable String> items();
    public static native void addAll(java.util.List<@NonNull String> items);
    public static native @Nullable String value();
    public static native @NonNull String text(@NonNull String s);
}
