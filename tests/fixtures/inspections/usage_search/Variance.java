package check;
import java.util.List;
import java.util.Map;
interface Generic<X> {
    void take(List<? super X> args);
    void high(List<? extends X> args);
    void exact(List<X> args);
    void wild(List<?> args);
    void fixed(List<String> args);
    <T extends Comparable<T> & java.io.Serializable> void ordered(Map<X, List<T[]>> args);
    <A extends Number> void bound(A arg);
    <A> void unbound(A arg);
}
abstract class Positive implements Generic<String> {
    public void take(List<? super String> args) {}
    public void high(List<? extends String> args) {}
    public void exact(List<String> args) {}
    public void wild(List<?> args) {}
    public void fixed(List args) {}
    public <B extends java.io.Serializable & Comparable<B>> void ordered(Map<String, List<B[]>> args) {}
    public void bound(Number arg) {}
    public <Y extends Object> void unbound(Y arg) {}
}
abstract class Negative implements Generic<Integer> {
    public void take(List<? extends Integer> args) {}
    public void high(List<Integer> args) {}
    public void exact(List<? super Integer> args) {}
    public void wild(List<Object> args) {}
    public void fixed(List<Integer> args) {}
    public <B extends Comparable<B>> void ordered(Map<Integer, List<B[]>> args) {}
    public void bound(Integer arg) {}
    public <T extends String> void unbound(T arg) {}
}
abstract class Raw implements Generic {
    public void take(List args) {}
    public void high(List<? extends Object> args) {}
    public void exact(List<Object> args) {}
    public void wild(List<?> args) {}
    public void fixed(List<String> args) {}
    public void bound(Number arg) {}
    public void unbound(Object arg) {}
}
