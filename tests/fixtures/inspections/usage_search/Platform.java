package check;
import java.util.AbstractList;
import java.util.function.Predicate;
import java.util.Collection;
abstract class BadFilter<E> extends AbstractList<E> {
    public boolean removeIf(Predicate<E> filter) { return false; }
    public boolean addAll(Collection<? super E> group) {return false;}
    public boolean retainAll(Collection<Object> group) {return false;}
    public <V> V[] toArray(V[] data) {return null;}
}
abstract class GoodFilter<U> extends AbstractList<U> {
    public boolean removeIf(Predicate filter) { return false; }
    public boolean addAll(Collection<? extends U> group) {return false;}
    public boolean retainAll(Collection<?> group) {return false;}
    public <V extends Number> V[] toArray(V[] data) {return null;}
}
