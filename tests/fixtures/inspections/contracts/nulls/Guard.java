
package nulls;
import org.jetbrains.annotations.Contract;
import org.jetbrains.annotations.NotNull;
import org.jetbrains.annotations.Nullable;

public abstract class Guard {
    @Contract("null -> fail") static native void present(Object arg);
    @Contract("!null -> fail") static native void missing(Object arg);
    @Contract("false, _ -> fail") static native void test(boolean expr, String reason);
    @Contract("true -> fail") static native void reject(boolean expr);
    @Contract("null -> true") static native boolean empty(Object s);
    @Contract("null -> false") static native boolean hasText(String s);
    @Contract(value="null -> true; !null -> false", pure=true) static native boolean absent(Object o);
    @Contract("null -> false; !null -> true") static native boolean exists(Object o);
    @Contract("_ -> fail") static native void fail(String reason);
    @Contract("-> fail") static native void fail();
    @Contract("null -> fail; !null -> param1") static native String required(String o);
    @Contract("null -> null; !null -> !null") static native String trim(String o);
    @Contract("_ -> !null") static native String defaulted(String s);
    @Contract("_, null -> fail") static native void check(String message, Object arg);
    @Contract("null, _ -> fail") static native void check(Object arg, int count);
    @Contract("null, null -> fail") static native void either(Object left, Object right);
    @org.springframework.lang.Contract("false, _ -> fail") static native void state(boolean expr, String reason);
    @org.springframework.lang.Contract("null -> true") static native boolean isEmpty(Object value);
    @Nullable static native String find(String key);
    @NotNull static native String get(String key);
    static native int use(@NotNull String arg);
}
