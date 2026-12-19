package check;
interface Mark {
    default void mark(){}
}
class Top {
    public void work(){}
}
class Sub extends Top {
    public void work(){}
    public void sub(){}
}
class Impl extends Sub implements Mark {}
class Side extends Top {}
class T { public void work(){} }
class U { public void work(){} }
class Box<T extends Top> {
    T saved;
    T load(){return saved;}
    void field(){saved.work();}
    void implicit(){load().work();}
    <T extends Sub> void shadow(T arg){arg.work();}
    <U extends T> void dependent(U arg){arg.work();}
    <U extends T> U follow(U x){return x;}
    <U extends Sub> void lower(U arg){follow(saved).work();arg.sub();}
    void classArg(T arg){arg.work();}
    void list(java.util.List<T> l){l.get(0).work();}
    <V extends Sub> void listSub(java.util.List<V> l){l.get(0).work();}
    void listUpper(java.util.List<? extends T> l){l.get(0).work();}
    void enclosed(){new Runnable(){public void run(){saved.work();}}.run();}
}
class Client {
    void explicitT(T item){item.work();}
    void explicitU(U item){item.work();}
    <T extends Top> void generic(T x){x.work();}
    <U extends Side> void inherited(U x){x.work();}
    <U extends Top & Mark> void both(U x){x.work();x.mark();}
    <U extends Sub & Mark> void bothSub(U x){x.work();x.mark();}
    <T extends Top,U extends T> void via(U x){x.work();}
    <T extends Sub,U extends T> void viaSub(U x){x.work();}
    <U extends Sub> void reference(U x){Runnable t=x::work;}
    <U extends Sub> void array(U[] x){x[0].work();}
    <U extends Sub> void box(Box<U> x){x.load().work();}
    void raw(Box x){x.load().work();}
    void upper(Box<? extends Sub> x){x.load().work();}
    void empty(Box<?> x){x.load().work();}
    void lower(Box<? super Sub> x){x.load().work();}
    <U extends Sub> void value(U x){var v = x;v.work();}
    <U extends Sub> void wide(U x){Top v = x;v.work();}
    <U extends Sub> void forwarded(U x){Box<U> b=new Box<>(); b.saved=x; b.saved.work();}
}
