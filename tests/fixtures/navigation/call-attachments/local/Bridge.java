package consumer;
import java.lang.annotation.Annotation;
import java.io.Serializable;

interface Provider {
    <A extends Annotation> A read(Class<A> type);
    <T extends CharSequence> T value(T arg);
    <K extends Comparable<? super K>> K compare(K arg);
}
public class Bridge<T extends Annotation> {
    private Provider p;
    public <A extends Annotation> A same(Class<A> t) { return p.read(t); }
    public <U extends Annotation> U other(Class<U> t) { return p.read(t); }
    public T fromClass(Class<T> t) { return p.read(t); }
    public <V extends T> V chain(Class<V> t) { return p.read(t); }
    public <V extends Annotation & Serializable> V both(Class<V> t) { return p.read(t); }
    public <V extends Serializable & Annotation> V second(Class<V> t) { return p.read(t); }
    public <U extends CharSequence> U direct(U t) { return p.value(t); }
    public <U extends Comparable<? super U>> U recursive(U t) { return p.compare(t); }
    public <U extends Comparable<U>> U self(U t) { return p.compare(t); }
    public <U extends Comparable<Object>> U wide(U t) { return p.compare(t); }
    public String plain(String t) { return p.value(t); }
    public Deprecated concrete(Class<Deprecated> t) { return p.read(t); }
}
