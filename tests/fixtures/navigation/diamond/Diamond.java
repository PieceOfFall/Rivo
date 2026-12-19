package check;
import java.util.*;
class Diamond {
    static class Holder<T> {
        Holder(Comparator<? super T> comp){}
        Holder(T t){}
        Holder(){}
        Holder(Set<T> data){}
        T get(){return null;}
    }
    static class Ignored<T> { Ignored(List<?> ignore){} }
    static class Box<T> { Box(List<? extends T> list){} }
    static class Pair<T,R> { Pair(R r,T t){} }
    static class Flip<A,B> extends Pair<B,A> { Flip(A a,B b){super(a,b);} }
    static <E> E chained(Comparator<? super E> c){return new Holder<E>(c).get();}
    static <E> E chainedExact(Comparator<E> c){return new Holder<E>(c).get();}
    static <E> Object untyped(Comparator<? super E> c){return new Holder<E>(c);}
    static <E> Holder<E> targeted(Comparator<? super E> c){return new Holder<E>(c);}
    static <E> Holder<E> condition(Comparator<? super E> c){return c==null? null:new Holder<E>(c);}
    static <E> Holder<E> parens(Comparator<? super E> c){return ((new Holder<E>(c)));}
    static <E> Object elem(E value){return new Holder<E>(value);}
    static <E> E setInput(Set<E> s){return new Holder<E>(s).get();}
    static <E> Object ignored(List<E> list){return new Ignored<E>(list);}
    static <E> Object projected(List<? extends E> list){return new Box<E>(list);}
    static <E> Object exact(List<E> list){return new Box<E>(list);}
    static <E> Object any(E e){return new Holder<Object>(e);}
    static <E> Holder<? extends E> up(E e){return new Holder<E>(e);}
    static <E> Holder<?> wildcard(E e){return new Holder<E>(e);}
    static <E> Holder<E> empty(){return new Holder<E>();}
    static <E> Object noBound(){return new Holder<E>();}
    static Object object(){return new Holder<Object>();}
    static <E,F> Object reverse(E e,F f){return new Pair<F,E>(e,f);}
    static <E,F> Pair<F,E> flip(E e,F f){return new Flip<E,F>(e,f);}
    static Object library(List<String> strings){return new ArrayList<String>(strings);}
    static String from(List<String> strings){return new ArrayList<String>(strings).get(0);}
    static String first(List<? extends String> a){return new ArrayList<String>(a).get(0);}
    static <E> Object iterable(List<? extends E> list){return new ArrayList<E>(list);}
    static <E> void consume(Holder<E> x, E e){}
    static <E> void argument(E value){consume(new Holder<E>(), value);}
    static <E> void vars(Comparator<? super E> c, E e) {
        Holder<E> set = new Holder<E>(c);
        set = new Holder<E>(c);
        Holder<E> ternary = c==null ? new Holder<E>() : new Holder<E>(c);
        var inferred = new Holder<E>(c);
        var x = new Holder<E>(e);
    }
}
