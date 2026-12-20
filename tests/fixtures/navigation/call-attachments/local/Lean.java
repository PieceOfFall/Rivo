package consumer;
import vendor.Factory;
public class Lean {
    public boolean matches(String value) {
        return "yes".equalsIgnoreCase(value) || "ok".equalsIgnoreCase(value);
    }
    public boolean check() {
        return Factory.start().check("x").check("y").param("z", "a", "b").end().ok();
    }
    public int size() {
        return Factory.of("x").get().length();
    }
    public int implicit() {
        return "test".trim().length();
    }
}
