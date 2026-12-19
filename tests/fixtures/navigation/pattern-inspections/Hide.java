package check;
class Parent {
    protected int path;
    private int lock;
    static int arg;
}
public class Hide extends Parent {
    private final int depth=1;
    static int data;
    public boolean parent(Object value){return value instanceof String path && path.isEmpty();}
    public boolean invisible(Object value){return value instanceof String lock && lock.isEmpty();}
    public static boolean staticOuter(Object value){return value instanceof String depth && depth.isEmpty();}
    public static boolean staticBase(Object value){return value instanceof String arg && arg.isEmpty();}
    public boolean member(Object value){return value instanceof String data && data.isEmpty();}
    public final class Inside {
        public boolean parent(Object value){return value instanceof String depth && depth.isEmpty();}
    }
    public static class Nested {
        public boolean parent(Object value){return value instanceof String depth && depth.isEmpty();}
        public boolean direct(Object value){return value instanceof String data && data.isEmpty();}
    }
    public boolean shadow(Object value){
        if(value instanceof String text) {
            class Inside {String text="value";boolean read(){return text.isEmpty();}}
            return new Inside().read();
        }
        return false;
    }
    public boolean lambda(Object value){
        if(value instanceof String text){
            java.util.function.BooleanSupplier s = () -> text.isEmpty();
            return s.getAsBoolean();
        }
        return false;
    }
}
