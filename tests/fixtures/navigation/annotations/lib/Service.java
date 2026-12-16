package lib;

import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.ElementType;
import java.lang.annotation.Target;
import java.util.List;
import java.util.Map;

@interface Internal { String value(); }
@Target(ElementType.TYPE_USE)
@interface Check {}

@Api("service")
public class Service {
    @Api("start")
    public Service() {}
    @Api
    public native void hello();
    @Api("quote\"s")
    public native String label(@Api("arg") String key);
    @Api(tags = {"one", "two"}, level = 2, type = String.class, enabled = true, policy = RetentionPolicy.RUNTIME)
    public native int many(String value);
    @Internal("hidden")
    public native void hidden();
    @Deprecated
    @Api("old")
    public native int old();
    public native List<@Check String @Check []> arrays();
    public native Map<String, List<? extends @Check Number>> nested();
    public native void wildcard(Map<@Check String, ? super @Check Long> values);
    public native void varargs(@Check String @Check ... args);
    @Api("multiply")
    public static synchronized int twice(int x) {return 2 * x;}
    public static strictfp double twice(double x) {return 2 * x;}
}
