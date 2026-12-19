package check;
import java.util.AbstractSet;
import java.util.Collection;
import java.util.List;
import java.util.function.Predicate;
import java.util.concurrent.BlockingQueue;
import java.lang.annotation.Annotation;
import java.lang.reflect.AnnotatedElement;
import java.lang.annotation.Target;
import java.lang.annotation.ElementType;
@Target(ElementType.TYPE_USE)
@interface Mark {}
abstract class Filter<T> extends AbstractSet<T> {
    @Override public boolean removeIf(Predicate<? super T> predicate) {return false;}
}
abstract class TaskQueue<E> implements BlockingQueue<E> {
    @Override public int drainTo(Collection<? super E> target) {return 0;}
    @Override public int drainTo(Collection<? super E> target, int count) {return 0;}
}
abstract class Element implements AnnotatedElement {
    @Override public <A extends Annotation> A[] getAnnotationsByType(Class<A> type) {return null;}
    @Override public <A extends Annotation> A getDeclaredAnnotation(Class<A> type) {return null;}
}
abstract class Parent<E> implements java.util.Comparator<E> {}
class ComparatorImpl extends Parent<@Mark Object> {
    @Override public int compare(@Mark Object left, @Mark Object right) {return 0;}
}
class Other extends Parent<@Mark String> {
    @Override public int compare(@Mark String left, @Mark String right) {return 0;}
    public int compare(int x, int y) {return x-y;}
}
class Negative implements java.util.Comparator<Number> {
    public int compare(Number left, Number right) {return 0;}
    public int compare(Object left, String right) {return 0;}
}
