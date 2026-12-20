package tester;
interface WideResult { long read(); }
interface NarrowResult { int read(); }
public class LambdaFrames {
    public int build(int flag) {
        WideResult expression = () -> 0xffffffff;
        WideResult block = () -> { return 0xffffffff; };
        NarrowResult narrow = () -> { return 0xffffffff; };
        NarrowResult shifted = () -> { return flag << 0; };
        WideResult cast = () -> { return (long)0xffffffff; };
        return 0xffffffff;
    }
    public long another() {
        NarrowResult nested = () -> { return 0xffffffff; };
        return 0xffffffff;
    }
}
