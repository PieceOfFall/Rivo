package tester;
public class LocalQualified {
    /** {@snippet :
     * LocalQualified.qualified(name);
     * unqualified(2);
     * Wrong.other(1);
     * LocalQualified.without();
     * String literal = "LocalQualified.inLiteral()";
     * // LocalQualified.inComment();
     * LocalQualified.value = 3;
     * } */
    public void display() {}
    public static void qualified(String x) {System.out.print(x);}
    public static void unqualified(int j) {System.out.print(j);}
    public static void other(int k) {System.out.print(k);}
    public static void without(int x) {System.out.print(x);}
    public static void inLiteral() {}
    public static void inComment() {}
    public static int value;
}
