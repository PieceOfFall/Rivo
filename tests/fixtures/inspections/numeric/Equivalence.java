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
}
