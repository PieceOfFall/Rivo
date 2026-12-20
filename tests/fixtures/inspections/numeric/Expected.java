package tester;
public class Expected {
    static final int SOURCE = (0Xffff_ffff);
    static final int ALIAS = SOURCE;
    static final int DECIMAL = -1;
    static int changing = 0xffffffff;
    static long field = SOURCE;
    static long[] array = {0xffffffff};
    static long widened = 0x80000000;
    static long signClear = 0x7fffffff;
    static long tooWide = 0xffffffffL;
    static long binary = 0b11111111111111111111111111111111;
    static long explicit = (long) 0xffffffff;
    static long viaAlias = ALIAS;
    static long viaDecimal = DECIMAL;
    static long viaMutable = changing;
    public long check(long flags, int shift, boolean test) {
        final int local = ((0xffff0000));
        long first = (local);
        long second = Expected.SOURCE;
        long shifted = 0xffffffff >>> shift;
        long distance = flags >> 0xffffffff;
        flags &= 0xffff0000;
        flags = (0x80000000);
        boolean comparison = 0xfffffffe < flags;
        long choice = test ? 0x80000000 : flags;
        long other = test ? 0x80000000 : shift;
        return (0xffffffff);
    }
    public boolean equality(long wide, int narrow, boolean a, boolean b) {
        boolean first = 0xffffffff == wide == a;
        boolean second = wide != SOURCE != a != b;
        boolean sameWidth = narrow == 0xffffffff == a;
        boolean differentToken = 0xffffffff == wide != a;
        boolean grouped = (wide == 0xffffffff) == a;
        boolean explicit = wide == (long) 0xffffffff == b;
        boolean tail = a == (wide == SOURCE);
        return first || second || sameWidth || differentToken || grouped || explicit || tail;
    }
}
