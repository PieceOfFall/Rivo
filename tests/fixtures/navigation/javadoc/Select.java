package check;
interface ParentA<E> {
    /** A. */
    void put(E input);
}
interface ParentB<E> extends ParentA<E> {
    /** B. */
    void put(E input);
}
class Base<E> implements ParentB<E> {
    /** Base. */
    public void put(E input) {} // probe
}
class Middle<E> extends Base<E> implements ParentB<E> {
    /** Middle. */
    public void put(E input) {} // probe
}
class First extends Base<String> {
    public void put(String input) {} // probe
}
class Second extends Middle<String> {
    public void put(String input) {} // probe
}
class Third extends Middle<Object> {
    public void put(Object input) {} // probe
}
class Fourth<V> extends Middle<V> {
    public void put(V input) {} // probe
}
class Fifth extends Middle {
    public void put(Object input) {} // probe
}
class Sixth extends Second {
    public void put(String input) {} // probe
}
class Direct implements ParentB<String> {
    public void put(String input) {} // probe
}
class Both implements ParentB<String>, ParentA<String> {
    public void put(String input) {} // probe
}
interface One {
    /** One. */
    int read();
}
interface Two extends One {
    int read(); // probe
}
interface Three extends Two {
    /** {@inheritDoc} */
    int read(); // probe
}
interface Four {
    /** Fourth. */
    int read();
}
class Triple implements Three, Four {
    public int read() {return 0;} // probe
}
class Selected implements Three, Four {
    /** Chosen {@inheritDoc Four}. */
    public int read() {return 1;} // probe
}
class Missing implements Three, Four {
    /** Chosen {@inheritDoc Missing}. */
    public int read() {return 2;} // probe
}
abstract class AbstractStore implements One,Four {}
class Joined extends AbstractStore {
    public int read() {return 2;} // probe
}
abstract class ImplementsOne implements One {
    /** Base read. */
    public int read(){return 3;}
}
abstract class Gathers extends ImplementsOne implements Four {}
class JoinedClass extends Gathers {
    public int read() {return 4;} // probe
}
interface Alpha { /** Alpha. */ int read(); }
interface BridgeA extends One,Four {}
class Composite implements BridgeA,Alpha {
    public int read() {return 5;} // probe
}
interface Empty extends One {
    /** @return hello */
    int read(); // probe
}
class Partial implements Empty {
    public int read() {return 5;} // probe
}
interface FQN extends java.util.function.IntConsumer {
    void accept(int x); // probe
}
class DirectFQN implements java.util.function.IntConsumer {
    public void accept(int x) {} // probe
}
interface WithData {
    /** source.
     * @param <T> Type.
     * @param value data
     * @return result
     */
    <T> T id(T value);
}
class Renamed implements WithData {
    public <U> U id(U newName){ return newName; } // probe
}
class Hollow implements WithData {
    /** local.
     * @param newName
     * @return
     */
    public <U> U id(U newName){ return newName; } // probe
}
