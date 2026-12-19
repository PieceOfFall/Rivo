package check;
public class Chain {
 public static class Parent {public void base(){}}
 public static class Child extends Parent {public void child(){}}
 public static class Side {public void side(){}}
 public static class Hold<V extends Parent> {
   public V get(){return null;}
   public Hold<V> put(V v){return this;}
 }
 public static class Bound<K,V extends K> {public V get(){return null;}}
 public static class Pair<T,U> {public T left(){return null;} public U right(){return null;}}
 public interface Producer<T> { T make(); }
 public static <T extends Parent> T id(T value){return value;}
 public static <T extends Parent> T make(){return null;}
 public static <T extends V, V extends Parent> T cross(){return null;}
 public static <T, V> Pair<T,V> both(){return null;}
 public static <T> T test(Object object){return null;}
 public static Side test(CharSequence object){return null;}
 public static <T extends Parent> T test(T value){return value;}
 public static Child raw(){return null;}
 public static <T> T first(T[] values){return null;}
 public static <T extends Parent> Hold<T> build(){return null;}
}
