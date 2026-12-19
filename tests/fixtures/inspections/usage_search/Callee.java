package tester;
public class Callee {
    public static int separateLink() {return 2;}
    public static int localLink() {return 3;}
    public static int staticImport() {return 4;}
    public static int literal() {return 1;}
    public static int overloaded() {return 3;}
    public static int overloaded(int n) {return n;}
    public static int actual() {return 1;}
    /** {@link #localLink()} {@link #overloaded} {@code #literal()} */
    public static void showTest() {}
}
