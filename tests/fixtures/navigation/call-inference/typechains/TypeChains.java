package check;
import java.util.*;
public class TypeChains {
    public static class All { public void touch(){} }
    public static class First extends All {
        public void touch(){}
        public void first(){}
    }
    public static class Second extends All {
        public void touch(){}
        public void second(){}
    }
    public static abstract class Items<I> implements Iterable<I> {}
    public static abstract class Derived<D> extends Items<D> {}
    public static abstract class Parent<S> extends AbstractList<S> {}
    public static abstract class Attr<K,V> implements Map<V,K> {}
    public static class Duo<A,B> {}
    public static class Opposite<A,B> extends Duo<B,A> {}
    public static class ListBox<X> {}
    public static class Enclosing<E> extends ListBox<Duo<String,E>> {}
    public static <T extends All> T one(Iterable<T> values){return null;}
    public static <T extends All> T next(Iterable<? extends T> values){return null;}
    public static <T> T raw(Iterable<T> values){return null;}
    public static <K,V> V value(Map<K,V> map){return null;}
    public static <K,V> K key(Map<K,V> map){return null;}
    public static <K,V> V second(Duo<K,V> pair){return null;}
    public static <K,V> V deep(ListBox<Duo<K,V>> pair){return null;}
}
