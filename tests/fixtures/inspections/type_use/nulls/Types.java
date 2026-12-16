package nulls;

import org.jspecify.annotations.NonNull;
import org.jspecify.annotations.Nullable;

public abstract class Types {
    public static native @Nullable String maybe();
    public static native @Nullable String[] elements();
    public static native String @Nullable [] array();
    public static native @NonNull String @Nullable [] outerOnly();
    public static native @Nullable String @NonNull [] elementsOnly();
    public static native String [] @Nullable [] rows();
    public static native String @Nullable [][] table();
    public static native @Nullable String[][] cells();
    public static native String trailing() @Nullable [];
    public static native @Nullable String trailingElements()[];
    public static native int @Nullable [] numbers();
    public static native @NonNull String[] values();
    public static native String @NonNull [] required();
    public static native int read(@NonNull String[] input);
    public static native int count(String @NonNull [] input);
    public static native int countMore(String input @NonNull []);
    public static native int readMatrix(String [] @NonNull [] input);
    public static native java.util.List<@Nullable String> names();
    public static native java.lang.@Nullable String qualified();
}
