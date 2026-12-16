package api;

@javax.annotation.CheckReturnValue
public class Service {
    public static native int find(String key);
    @com.google.errorprone.annotations.CanIgnoreReturnValue
    public static native int record(String name);
}
