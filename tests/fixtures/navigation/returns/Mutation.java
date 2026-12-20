package reference;

public final class Mutation {
    private int state;
    private int[] items;
    private volatile int flag;
    public int own() { return ++this.state; }
    public int other(Mutation peer) { return ++peer.state; }
    public int local(int state) { return ++state; }
    public int readFlag(int flag) { return flag; }
    public int readThis(int flag) { return this.flag; }
    public int readPeer(Mutation peer) { return peer.flag; }
    public int arrayAlias(int[] input) { int[] v = input; return ++v[0]; }
    public int arrayRewritten(int[] input) { int[] v = new int[1]; v = input; return ++v[0]; }
    public int arrayFresh() { int[] v; v = new int[1]; return ++v[0]; }
    public int arrayList() { int[] v = {1}; return ++v[0]; }
    public int arrayField() { return ++this.items[0]; }
    public int locked() { synchronized(this) { return state; } }
    public Mutation fluent() { state++; return this; }
    public int delegatesOwn() { return own(); }
    public int delegatesOther(Mutation peer) { return peer.own(); }
    public int callsTwice() { return own() + own(); }
    public int overloaded(int x) { return change(x); }
    public int overloadedString(String x) { return change(x); }
    private int change(int x) { return x + 1; }
    private int change(String x) { return ++state; }
    public int throwsOnly() { throw new RuntimeException(); }
    public int localClass() { class X { int f() { return ++state; } } return state; }
    public Runnable deferred() { return () -> state++; }
    public void callStatic(String s) { System.out.println(s); }
    public int shadowedLibrary(String s) { return Math.abs(s.length()); }
    public int localMath(int x) { return Math.abs(x); }
    public static final class Math {
        static int n;
        static int abs(int x) { return ++n; }
    }
}
