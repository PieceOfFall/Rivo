package lib;

@Api("numbers")
public final class Values {
    public static final boolean READY = true;
    public static final byte MASK = -1;
    public static final short SMALL = 255;
    public static final int COUNT = -27;
    public static final long OFFSET = 4294967301L;
    public static final char LETTER = 'X';
    public static final char LINE = '\n';
    public static final float RATE = 1.25f;
    public static final double UNIT = 1.0;
    public static final double INFINITE = 1.0 / 0;
    public static final double INVALID = 0.0 / 0;
    public static final String TEXT = "中文: \"ok\"\n\\";
    public static final String SYMBOL = "\u0000\uD83D\uDE00";
    public static final int VARIABLE = Integer.parseInt("4");

    @Api(value = "size", level = 3)
    public static final int SIZE = 100;
    @Deprecated
    public static final String TITLE = "archived";

    private Values() {}
}
