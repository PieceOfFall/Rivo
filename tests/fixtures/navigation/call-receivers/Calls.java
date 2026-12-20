package check;
interface Root<V> {void act();}
interface Named<T> extends Root<T> {void act();}
interface Derived<T> extends Named<T> {}
class Fixed implements Derived<String> {public void act(){}}
class Loose<S> implements Derived<S> {public void act(){}}
class Inherited extends Loose<String> {public void act(){}}
class Raw extends Loose {public void act(){}}
class Mark extends Fixed {public void act(){}}
class Calls {
    void root(Root<?> a){a.act();}
    void different(Root<Integer> a){a.act();}
    void base(Named<String> a){a.act();}
    void wrong(Named<Integer> a){a.act();}
    void any(Named<?> a){a.act();}
    void upper(Named<? extends String> a){a.act();}
    void lower(Named<? super String> a){a.act();}
    void erased(Named a){a.act();}
    void derived(Derived<?> a){a.act();}
    void indirect(Derived<String> a){a.act();}
    void via(Loose<String> a){a.act();}
    void wrongVia(Loose<Integer> a){a.act();}
    void viaAny(Loose<?> a){a.act();}
    void fixed(Fixed a){a.act();}
    void mark(Mark a){a.act();}
    void inherited(Inherited a){a.act();}
    void raw(Raw a){a.act();}
    <X> void generic(Named<X> a){a.act();}
    <V extends Named<String>> void bounded(V a){a.act();}
    <V extends Root<String>> void boundedRoot(V a){a.act();}
    <V extends Fixed> void boundedFixed(V a){a.act();}
    void anyRef(Named<?> a){Runnable p=a::act;}
    void exactRef(Named<String> a){Runnable p=a::act;}
    void wrongRef(Named<Integer> a){Runnable p=a::act;}
    void anyGet(java.util.List<Named<?>> l){l.get(0).act();}
    void get(java.util.List<Named<String>> l){l.get(0).act();}
    void boundGet(java.util.List<? extends Named<?>> l){l.get(0).act();}
}
