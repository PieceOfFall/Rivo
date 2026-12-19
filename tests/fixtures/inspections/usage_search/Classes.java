package check;
import java.util.List;
class Superclass<T> {
    public void nested(List<T> arg) {}
    public void bounded(List<? extends T> arg) {}
    public void fixedParam(List<String> arg) {}
    public void unbounded(List<?> arg) {}
    public void plain(T arg) {}
    public <Y> void generic(List<Y> arg) {}
}
class Child<U> extends Superclass<U> {
    public void nested(List<Object> arg) {}
    public void bounded(List<? extends Object> arg) {}
    public void fixedParam(List<String> arg) {}
    public void unbounded(List<? extends Object> arg) {}
    public void plain(Object arg) {}
    public <V> void generic(List<V> arg) {}
}
class Plain extends Superclass {
    public void nested(List<Object> arg) {}
    public void bounded(List<?> arg) {}
    public void fixedParam(List<String> arg) {}
    public void unbounded(List<?> arg) {}
    public void plain(Object arg) {}
    public <V> void generic(List<V> arg) {}
}
class Bounded<W extends Number> extends Superclass<W> {
    public void plain(Number arg) {}
}
class Rejected<W extends Number> extends Superclass<W> {
    public void plain(Object arg) {}
}
