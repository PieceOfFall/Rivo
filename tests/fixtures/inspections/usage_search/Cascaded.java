package check;
import java.util.List;
interface Acceptor<T> {
    void consumeValue(T input);
    <A extends T> void consumeTyped(A input);
}
abstract class Intermediate<T> implements Acceptor<List<? super T>> {}
class Concrete extends Intermediate<String> {
    public void consumeValue(List<? super String> input) {}
    public <B extends List<? super String>> void consumeTyped(B input) {}
}
class Skewed extends Intermediate<String> {
    public void consumeValue(List<? extends String> input) {}
    public <B extends List<String>> void consumeTyped(B input) {}
}
