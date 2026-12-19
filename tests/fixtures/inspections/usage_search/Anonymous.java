package tester;
import java.util.AbstractSet;
import java.util.stream.Stream;
import java.util.Iterator;
abstract class Intermediate<T> extends AbstractSet<T> {}
public class Anonymous {
    public static Intermediate<String> instance() {
        return new Intermediate<String>() {
            @Override public Stream<String> parallelStream() {return null;}
            @Override public Iterator<String> iterator() {return null;}
            @Override public int size() {return 0;}
            public boolean remove(String value) {return false;}
        };
    }
}
