package check;
import java.util.ArrayList;
import java.util.AbstractList;
import java.util.List;
import java.util.concurrent.Future;
import java.util.concurrent.ExecutionException;
class FromList extends ArrayList<String> {
    public String get(int index) {return "";} // probe
    public String remove(int index) {return "";} // probe
    public boolean remove(Object item) {return false;} // probe
    public boolean add(String word) {return false;} // probe
    public String get(String index) {return "";} // probe
}
abstract class FromAbstract extends AbstractList<String> implements List<String> {
    public String get(int index) {return "";} // probe
    public String remove(int index) {return "";} // probe
    public boolean add(String word) {return false;} // probe
}
interface Waiting<E> extends Future<E> {
    E get() throws InterruptedException,ExecutionException; // probe
}
abstract class WaitImpl implements Waiting<String> {
    public String get() throws ExecutionException {return "";} // probe
}
interface HasEquals {
    boolean equals(Object other); // probe
    int hashCode(); // probe
}
class HasEquality implements HasEquals {
    public boolean equals(Object other) {return false;} // probe
    public int hashCode() {return 7;} // probe
}
