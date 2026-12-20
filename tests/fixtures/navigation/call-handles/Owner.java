package checked;

import java.lang.invoke.MethodHandles;
import static java.lang.invoke.MethodType.methodType;
class Owner {
    private int value() { return 0; }
    private static int mode() { return 1; }
    void local() throws Exception {
        MethodHandles.lookup().findVirtual(Owner.class, "value", methodType(int.class));
        MethodHandles.lookup().findStatic(Owner.class, "mode", methodType(int.class));
    }
    void declared() throws Exception { Owner.class.getDeclaredMethod("value"); }
    void pub() throws Exception { Owner.class.getMethod("value"); }
    void nested() throws Exception { MethodHandles.lookup().findVirtual(Inner.class, "value", methodType(int.class)); }
    static class Inner {
        private int value() { return 1; }
        void nested() throws Exception {
            MethodHandles.lookup().findVirtual(Owner.class, "value", methodType(int.class));
            MethodHandles.lookup().findStatic(Owner.class, "mode", methodType(int.class));
        }
        void declared() throws Exception { Owner.class.getDeclaredMethod("value"); }
        void pub() throws Exception { Owner.class.getMethod("value"); }
    }
}
class Other {
    void external() throws Exception {
        MethodHandles.lookup().findVirtual(Owner.class, "value", methodType(int.class));
        MethodHandles.lookup().findStatic(Owner.class, "mode", methodType(int.class));
        Owner.class.getDeclaredMethod("value");
        Owner.class.getMethod("value");
    }
}
