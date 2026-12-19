package tester;
import java.util.List;
class Base<T> {
    protected void accept(T x) {}
    private void hidden(int n) {}
    protected static void show() {}
    protected static class Hidden {
       protected final class Inside { protected int field; protected void run() {} }
    }
}
final class Derived extends Base<String> {
    protected void accept(String x) {}
    protected void accept(int x) {}
    protected void hidden(int n) {}
    protected static void show() {}
    protected Object clone() throws CloneNotSupportedException { return super.clone(); }
    protected @java.lang.SafeVarargs final void safe(List<String>... x) {}
    @SafeVarargs private final void instance(List<String>... x) {}
    @SafeVarargs private static final void method(List<String>... x) {}
    @java.lang.Override protected void absent() {}
}
final class Incomplete extends Missing {
    protected int x;
    protected Incomplete() {}
    protected void fn() {}
}
enum Constant {
   A {void state(){}}, B;
   protected void go(){}
   protected final void done(){}
   void state(){}
}
final class Masked {
    @interface SafeVarargs {}
    @SafeVarargs private final void fake(List<String>... x) {}
    @SafeVarargs public static void simple(int... x) {}
}
