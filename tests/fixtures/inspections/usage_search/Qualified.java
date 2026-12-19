package tester;
abstract class Box<T> {
    abstract class Part<K> {
        abstract void accept(T key, K value);
    }
}
public class Qualified extends Box<String> {
    public class Impl extends Box<String>.Part<Integer> {
        @Override public void accept(String text, Integer x) {}
        public void accept(Integer value, String s) {}
    }
}
