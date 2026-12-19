package check;
import java.util.*;
import java.util.concurrent.*;
class Related {
    static class View<A> implements Iterable<A>, Iterator<A> {
        View(A[] elements){}
        public Iterator<A> iterator(){return this;}
        public boolean hasNext(){return false;}
        public A next(){return null;}
    }
    static class Nest<A> extends AbstractSet<Set<A>> {
        Nest(Set<A> s){}
        public int size(){return 0;}
        public Iterator<Set<A>> iterator(){return null;}
    }
    static class Base<E> { Base(Map<E,Integer> map){} }
    static class Extension<E> extends Base<E> {
        Extension(){super(new HashMap<E,Integer>());}
    }
    static class Group<T> {
        Group(ConcurrentMap<T,Integer> map) {}
        Group(String value) {}
    }
    static class Empty<T> { Empty(){} }
    static class Constraint<T extends Number> {}
    static <A> Iterable<A> array(A[] input){return new View<A>(input);}
    static <A> Iterator<A> stream(A[] input){return new View<A>(input);}
    static <A> Set<Set<A>> nest(Set<A> input){return new Nest<A>(input);}
    static <A> Object nestOnly(Set<A> input){return new Nest<A>(input);}
    static <A> Group<A> wrap(){return new Group<>(new ConcurrentHashMap<A,Integer>());}
    static <A> Group<A> full(){return new Group<A>(new ConcurrentHashMap<A,Integer>());}
    static <A> void insert(Map<String,Map<A,Integer>> map){map.put("item", new LinkedHashMap<A,Integer>());}
    static <A> void append(List<Set<A>> list){list.add(new HashSet<A>());}
    static <A> void object(List<Object> list){list.add(new HashSet<A>());}
    static <A> List<A> simple(){return new ArrayList<A>();}
    static <A> Set<A> poly(boolean b, Iterable<? extends A> elems) {
        return b ? new HashSet<A>((Collection<? extends A>)elems) : new HashSet<A>();
    }
    static <A> void wrong(List<Set<?>> list){list.add(new HashSet<A>());}
    static <A,B> void only(A value, Empty<B> box){}
    static <A,B> void unused(A value){only(value,new Empty<B>());}
    static Object upper(){return new Constraint<Number>();}
    static Object lower(){return new Constraint<Integer>();}
    static <A> Runnable anonymous(){return new Runnable(){public void run(){}};}
    static <A> Callable<A> fun(){return new Callable<A>(){public A call(){return null;}};}
    static <A> Callable<A> method(){return new Callable<A>(){public A call(){return null;} void other(){}};}
}
