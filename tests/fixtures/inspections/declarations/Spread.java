package tester;
import java.util.List;
import java.util.Map;
public class Spread<T> {
    static class Raw {}
    public static <S> void typeParameter(S... values) {}
    public void typeVariable(T... values) {}
    public void known(Raw... values) {}
    public void wild(Map<?,?>... values) {}
    public void upper(List<? extends Object>... values) {}
    public void wildcardArray(List<?>[]... values) {}
    public void actualArray(List<String>[]... values) {}
    private void hidden(List<Integer>... values) {}
    public void assigned(List<String>... values) { values = null; }
    public void assignedAfter(List<String>... values) { System.out.println(values); values=null; }
    public void writeElement(List<String>... values) {values[0]=null;}
    public void consumer(List<String>... values) {System.out.println(values[0]);}
    @SafeVarargs public static void unnecessary(Raw... values) {}
    @SafeVarargs public static void wildSafe(List<?>... values) {}
    @SafeVarargs public static void typedSafe(List<Integer>... values) {}
    @SuppressWarnings("unchecked") public void silence(T... values) {}
    @SuppressWarnings("varargs") public void different(T... values) {}
    @SuppressWarnings("SafeVarargsDetector") public void still(T... values) {}
}
record Packed(List<String>... data) {}
record Fixed(List<String>... data) { Fixed {} }
