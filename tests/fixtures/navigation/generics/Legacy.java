package sample;
interface Sink<E> { boolean append(E entry); }
class Store<E> implements Sink<E> {
    public boolean append(E entry) { return true; }
    E read() { return null; }
    void copy() { append(read()); }
}
class Token {}
class Modern<E> extends Store<E> {
    public boolean append(E value) { return super.append(value); }
}
class Legacy extends Store {
    boolean implicit(Token token) { return append(token); }
    boolean explicit(Token token) { return this.append(token); }
}
class Marker {}
class Detail extends Marker {}
class Bounded<T extends Marker> {
    void write(T value) {}
    void write(String value) {}
    T get() { return null; }
}
class Use {
    void raw(Store item, Token token) { item.append(token); }
    void typed(Store<Token> item, Token token) { item.append(token); }
    void number(Store item) { item.append(1); }
    void inherited(Legacy instance, Token token) { instance.append(token); }
    void bounded(Bounded box, Detail value) { box.write(value); }
    void other(Bounded box) { box.write("other"); }
    void parent(Marker m) {}
    void parent(Detail d) {}
    void erased(Bounded box) { parent(box.get()); }
    void concrete(Bounded<Detail> box) { parent(box.get()); }
}
