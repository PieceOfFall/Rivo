package tester;
import java.util.List;
class Complex<T> {
    static <E> void var(E... v) { Complex.<E>var(v); }
    static void unknown(Missing... v) {}
    public void array(T[]... v) { if (v == null) return; }
    void varWrite(List<String>... names) { (names) = null; }
    void varShadow(List<String>... names) { class Inner { Object names; void set() {names = null;} } }
    public void varNonFinal(final List<String>... names) {}
    @SafeVarargs public void nonFinal(Integer... names) {}
    @SafeVarargs private void asPrivate(List<?>... names) {}
    @SafeVarargs Complex(T... names) {}
    Complex(List<T>... names) {}
    @SuppressWarnings("unchecked") @SafeVarargs static void asInts(int... names) {}
    @SuppressWarnings("SafeVarargsOnNonReifiableType") @SafeVarargs static void asAny(List<?>... names) {}
}
record RecordOne(List<String>... values) { RecordOne(List<String>... values) {this.values=values;} }
record RecordTwo(List<String>... values) { RecordTwo {} }
record RecordThree(List<String>... values) {}
record RecordFour(List<String>... values) {RecordFour() { this(List.of("N")); }}
