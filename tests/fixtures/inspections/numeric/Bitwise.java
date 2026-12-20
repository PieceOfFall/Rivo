package tester;
public abstract class Bitwise {
    abstract int read();
    int mask(int x) { return x & -1; }
    long zero(long x) { return x & 0; }
    int shift(int x) { return x << 0; }
    long sign(long x) { return x ^ -1; }
    int chain(int x, int y) { return x | 0 | y; }
    int same(int x) { return x & x; }
    long inverse(long x) { return x | ~x; }
    int different(int x, int y) { return x ^ y; }
    int nested(int x) { return ~~~x; }
    int decrement(int x) { return ~(x - 1); }
    int effect() { return read() & read(); }
    boolean bool(boolean x) { return x & x; }
    int parens(int x) { return x | (0); }
    long positive(long x) { return x & 0xffffffffL; }
    long all(long x) { return x & 0xffffffffffffffffL; }
    int distance(int x) { return x >> -1; }
    int multiple(int x) { return x & -1 & 0; }
    int sub(int x) { return (x ^ 0) & -1; }
    int local(int x) { final int none = 0; return x | none; }
    int repeated(int x, int y) { return x|0|y|0; }
    int barrier(int x, int y) { return (x | 0) | y; }
    int change(int x, int y) { return x << 0 >> y; }
    int right(int x, int y) { return x | y & -1; }
    int grouped(int x, int y) { return x | (0 | y); }
    int distanceChain(int x) { return x<<0<<1; }
}
