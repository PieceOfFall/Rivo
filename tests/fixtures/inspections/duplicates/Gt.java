package tester;
public class Gt {
    public int first(int a, int b) {
        a = a > 700 ? 2 : 3;
        a = a > 701 ? 2 : 3;
        a = a > 702 ? 2 : 3;
        a = a > 703 ? 2 : 3;
        a = a > 704 ? 2 : 3;
        a = a > 705 ? 2 : 3;
        a = a > 706 ? 2 : 3;
        a = a > 707 ? 2 : 3;
        a = a > 708 ? 2 : 3;
        return a + 42;
    }
    public int second(int a, int b) {
        a = 700 < a ? 2 : 3;
        a = 701 < a ? 2 : 3;
        a = 702 < a ? 2 : 3;
        a = 703 < a ? 2 : 3;
        a = 704 < a ? 2 : 3;
        a = 705 < a ? 2 : 3;
        a = 706 < a ? 2 : 3;
        a = 707 < a ? 2 : 3;
        a = 708 < a ? 2 : 3;
        return a + 42;
    }
}
