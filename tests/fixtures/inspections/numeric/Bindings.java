package tester;
public class Bindings {
    public long field() { return Masks.DIRECT; }
    public long argument(int DIRECT) { return DIRECT; }
    public long shadow() {
        final int DIRECT = (0xfffffffe);
        return DIRECT;
    }
    public long decimal() {
        final int DIRECT = -1;
        return DIRECT;
    }
    public long localOnly() {
        final int LOCAL = 0x80000000;
        return LOCAL;
    }
    public long qualified(int DIRECT) { return Masks.DIRECT; }
}
