package tester;
public class Edges {
    long later(int x, long y) { return x & 0 & y; }
    int narrow() { return 0 << 1L; }
    long wide() { return 0L >>> 2; }
    int after(int x) { return x | /*tail*/ 0; }
    int before(int x) { return 0 | /*head*/ x; }
    int parentheses(int x) { return x & (-1); }
    int unary(int x) { return x & -(1); }
    int cast(int x) { return (byte)x ^ -1; }
    int xor(int x) { return -1 ^ (x - 1); }
    int sign(int x) { return x ^ (0xffff_ffff); }
    long mask(long x) { return x & 0x00000000ffffffffL; }
    int octal(int x) { return x & 037777777777; }
    long unsigned(long x) { return x ^ 0b11111111111111111111111111111111; }
    int character(int x) { return x | '\0'; }
}
