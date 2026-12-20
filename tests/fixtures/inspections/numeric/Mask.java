package check;
public class Mask {
    public long mask(long src, int shift) {return 0xffffffff & src >> shift;}
}
