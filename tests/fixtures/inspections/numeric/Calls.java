package tester;
public class Calls {
    static void wide(long value) {}
    static void either(long value) {}
    static void either(int value) {}
    static void assertEquals(long a, long b) {}
    static void many(long... values) {}
    public void check() {
        wide(0xffffffff);
        either(0xffffffff);
        assertEquals(0xffffffff, 1);
        assertEquals((0xffffffff), 1L);
        many(1, 0xffffffff);
        new Holder(0xffffffff);
    }
}
class Holder { Holder(long value) {} }
