package tester;
public abstract class Equivalence {
    int field;
    int getField() { return field; }
    abstract int impure();
    int direct() { return this.field ^ field; }
    int different(Equivalence other) { return field ^ other.field; }
    int same(Equivalence other) { return other.field & other.field; }
    int swapped(int x, int y) { return (x + y) ^ (y + x); }
    int values() { return 16 ^ 0x10; }
    long widths() { return 16 ^ 16L; }
    int array(int[] data, int index) { return data[index] & data[index]; }
    int increments(int x) { return x++ ^ x++; }
    int calls() { return impure() | impure(); }
    int reads() { return getField() ^ getField(); }
    int repeated(int x) { return ~x ^ ~x; }
    int flat(int x, int y, int z) { return (x + y + z) ^ (x + y + z); }
    int swappedPrefix(int x, int y, int z) { return (x + y + z) ^ (y + x + z); }
    int differentShape(int x, int y, int z) { return ((x + y) + z) ^ (x + y + z); }
    int nestedPair(int x, int y, int z) { return ((x + y) + z) ^ ((y + x) + z); }
    int rightPair(int x, int y, int z) { return (x + (y + z)) ^ (x + y + z); }
    int longPrefix(int x, int y, int z) { return (x + y + z + 1) ^ (y + x + z + 1); }
    int innerPair(int x, int y, int z) { return ((x + y) + z + 1) ^ ((y + x) + z + 1); }
    int textOrder(int m) { return (field + m) ^ (m + this.field); }
    int wrapped(int m) { return (field + m) ^ ((m) + (field)); }
    int labels() { return (2 + 16) ^ (2 + 0x10); }
    int numericOrder() { return (4 + 2) ^ (0x4 + 2); }
}
