package check;
@java.lang.annotation.Target({java.lang.annotation.ElementType.TYPE_USE,java.lang.annotation.ElementType.TYPE_PARAMETER})
@interface Mark {}
/**
 * Description.
 * @param <B> Second.
 * @param <A> First.
 * @param <C> Third.
 * @param <D> Extra.
 * @param avoid NonType.
 * @return No.
 */
class Shapes<A, B extends Number, C extends Object> { // probe
    public native synchronized void example(int i); // probe
    private static final <T extends @Mark Object> void typed(T input) {} // probe
}
class Marked<@Mark K extends @Mark Object, V extends @Mark Number & Comparable<V>> extends Shapes<K,V,K> { // probe
    @Mark public K value(K one, V two) { return one; } // probe
}
class Plain<A extends Number, B extends Number> { // probe
}
class LongLine<T extends @Mark Object> { // probe
    void longLine(T val) {} // probe
}
interface Defaulted {
    public default String name() { return ""; } // probe
    public static String shared() { return ""; } // probe
    public abstract void accept(); // probe
    private void local() {} // probe
}
