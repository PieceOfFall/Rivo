package consumer;
import static types.Checks.sdk;

public class Variance {
    interface Right extends Comparable<Right> {}
    interface Wide extends Comparable<Object> {}
    interface Different extends Comparable<String> {}
    interface Narrow extends Comparable<Child> {}
    interface Child extends Narrow {}
    interface Raw extends Comparable {}
    interface Pair<T> extends Comparable<T> {}
    interface Layer extends Pair<String> {}
    interface Recursive extends Pair<Recursive> {}
    interface Sub extends Right {}
    interface Parent<T> {}
    interface Implicit extends Comparable<Parent<String>>, Parent<Integer> {}
    public void probe0(Right p) { sdk(p).equalTo(null); }
    public void probe1(Wide p) { sdk(p).equalTo(null); }
    public void probe2(Different p) { sdk(p).equalTo(null); }
    public void probe3(Narrow p) { sdk(p).equalTo(null); }
    public void probe4(Child p) { sdk(p).equalTo(null); }
    public void probe5(Raw p) { sdk(p).equalTo(null); }
    public void probe6(Layer p) { sdk(p).equalTo(null); }
    public void probe7(Recursive p) { sdk(p).equalTo(null); }
    public void probe8(Sub p) { sdk(p).equalTo(null); }
    public void probe9(Implicit p) { sdk(p).equalTo(null); }
    public void probe10(Pair<String> p) { sdk(p).equalTo(null); }
    public void probe11(Pair<?> p) { sdk(p).equalTo(null); }
    public void probe12(java.time.LocalDate p) { sdk(p).equalTo(null); }
    public void probe13(java.net.URI p) { sdk(p).equalTo(null); }
    public void probe14(java.lang.Object p) { sdk(p).equalTo(null); }
    public void probe15(Comparable<String> p) { sdk(p).equalTo(null); }
    public void probe16(Comparable<Object> p) { sdk(p).equalTo(null); }
}
