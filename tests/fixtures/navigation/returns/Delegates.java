package reference;

import java.lang.reflect.Constructor;

public final class Delegates {
    public static Object reflective(Class<?> type) {
        try {
            return type.getDeclaredConstructor().newInstance();
        } catch (Exception ex) {
            throw new IllegalStateException(ex);
        }
    }
    public static Object direct(Constructor<?> constructor) throws Exception {
        return constructor.newInstance();
    }
    public static Object viaArgs(Constructor<?> constructor, Object[] args) throws Exception {
        return constructor.newInstance(args);
    }
    public static Object sameName(Factory factory) {
        return factory.newInstance();
    }
    public static Object maybeNull(Class<?> type, boolean b) throws Exception {
        return b ? null : type.getDeclaredConstructor().newInstance();
    }
    public static Object identity(Object input) { return java.util.Objects.requireNonNull(input); }
    public static Object identityWithMessage(Object input) { return java.util.Objects.requireNonNull(input, "input"); }
    public static Object lazyMessage(Object input) { return java.util.Objects.requireNonNull(input, () -> "input"); }
    public static Object custom(Object input) { return Objects.requireNonNull(input); }
    public static Object viaLeft(boolean b, Constructor<?> c, Factory f) throws Exception {
        return b ? c.newInstance() : f.newInstance();
    }
    public interface Factory {
        Object newInstance();
    }
    public static class Objects {
        static Object requireNonNull(Object arg) { return null; }
    }
}
