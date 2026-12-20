package defaults;
import org.jspecify.annotations.*;

public final class Defaults<T> {
    public String fixed() { return "ok"; }
    public int len(String s) { return s.length(); }
    public byte[] array(int n) { return new byte[n]; }
    public T generic(T s) { s.hashCode(); return s; }
    public int genericInput(T s) { return s.hashCode(); }
    public int genericArray(T[] s) { return s.length; }
    public String mayNull(boolean b) { return b ? null : "x"; }
    @NullUnmarked public int optOut(String s) { return s.length(); }
    @NullUnmarked public String maybe() { return null; }
    @NullMarked public String optIn() { return "ok"; }
    @Nullable public String explicit() { return new String(); }
    public String testGuard(String s) { if (s == null) throw new IllegalStateException(); return s; }
    public static class Child {
        public static int child(String s) { return s.length(); }
    }
}
