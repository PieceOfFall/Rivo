package tester;
public class Members {
    public static final int ONE = 1;
    public static final int TWO = 2;
    public static final int THREE = 3;
    public static final int shadow = 4;
    public void shadow() {}
    public void plain() {}
    public void named() {}
    public void see() {}
    public void label() {}
    public void code() {}
    public void escaped() {}
    public void overload() {}
    public void overload(int a) {System.out.print(a);}
    public void typed() {}
    public void typed(long a) {System.out.print(a);}
    public void bad() {}
    public void variadic(int... values) {System.out.print(values);}
    public void inline() {}
    public void comment() {}
    public void dangling() {}
    public void plainWord() {}
}
