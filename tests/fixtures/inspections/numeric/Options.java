package tester;
public class Options {
    static final int NONE = 1 - 1;
    static final long ALL = -1L;
    int zero(int x) { return x | NONE; }
    long ones(long x) { return x & ALL; }
    int local(int x) { int mask = 0; return x | mask; }
    int parens(int x) { return x | (0); }
    int literal(int x) { return x | 0; }
}
