package tester;
import java.util.*;
class Outer<X> {
    class Inner {}
    static class Nested {}
    class Typed<P> {}
    void member(Inner... x) {}
    void staticNested(Nested... x) {}
    void own(Typed<?>... x) {}
}
class Bounds {
    public void nested(Outer<String>.Inner... n) {}
    public void raw(Outer.Inner... n) {}
    public void any(Outer<?>.Inner... n) {}
    public void typed(Outer<Integer>.Typed<?>... n) {}
    public void generic(Outer<Integer>.Typed<String>... n) {}
    public void innerArray(Outer<String>.Inner[]... n) {}
    public static <T> void shortForm(T... values) { class Local { void set(){values = null;} } }
    public static <T> void localShadow(T... values) { class Local { Object[] values; void set(){ values = null;} } }
    public final <T> void scoped(T... values) { this.values = null; }
    Object values;
    public static <T> void paren(T... arg) { ((arg)) = null; }
}
