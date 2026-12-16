package api;

import org.jetbrains.annotations.Contract;
import org.jetbrains.annotations.NotNull;
import org.jetbrains.annotations.Nullable;

public final class Rules {
    private Rules() {}

    @Nullable public static native String lookup(String key);
    @NotNull public static native String lookup(int key);
    public static native void accept(@NotNull String key, @Nullable String label);
    public static native void accept(int key, @NotNull String label);
    @Contract("null -> fail") public static native void present(Object value);
    @Contract("false, _ -> fail") public static native void check(boolean condition, String name);
    @Contract("null -> true; !null -> false") public static native boolean absent(Object value);
    @Contract("null -> null; !null -> !null") public static native String normalize(String s);
    @Contract(value = "_ -> param1", pure = true) public static native String copy(String s);
    @Contract(pure = true) public static native int score(String s);
    @Contract(pure = false) public static native int record(String s);
    @javax.annotation.CheckReturnValue public static native int select(String s);
    @javax.annotation.Nullable public static native String runtime(String s);
    public static native void both(@javax.annotation.Nonnull String s, String tail);
    @org.springframework.lang.Contract("null -> fail") public static native void required(Object s);
    @Deprecated public static native int old(String s);
    public static native int old(int n);
    @Deprecated public static final int LEGACY = 1;
    @Deprecated public static native <T> T instance(T x);
    @Deprecated public static native int extra(String... args);
    @Deprecated public static native void mix(String s, int n);
    @Deprecated public static native void simple();
}
