package tester;

class Parent {
    protected void inherited(int n) {}
    protected void implicit() {}
}
public final class Frozen extends Parent {
    protected int a, b;
    protected static String staticValue;
    protected Frozen() {}
    protected Frozen(int n) {a=n;}
    protected static void actStatic() {}
    protected void act() {}
    protected void inherited(int n) {super.inherited(n+1);}
    @Override protected void implicit() {}
    @Override protected final Object clone() throws CloneNotSupportedException {return super.clone();}
    protected final void combined() {}
    public final void read() {}
    private final void hidden() {}
    public static final void staticRead() {}
    private static final void privateStatic() {}
    protected class Inner {}
    protected interface InnerFace {}
    protected enum E { ONE }
    protected static class InnerStatic {}
    @SuppressWarnings("FinalMethodInFinalClass") public final void left() {}
    @SuppressWarnings("ProtectedMemberInFinalClass") protected int okay;
    @SuppressWarnings("FinalPrivateMethod") private final void less() {}
}
class Open {
    protected int exposed;
    private final void hiddenOpen() {}
    public final void readOpen() {}
    private static final void both() {}
}
enum Choice { A; public final void done() {} protected void helper() {} }
record Point(int x) { public final void onRecord() {} protected void another() {} }
