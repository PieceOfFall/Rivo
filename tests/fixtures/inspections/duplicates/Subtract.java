package tester;
public class Subtract {
    public int first(int a, int b) {
        a = a - 500;
        a = a - 501;
        a = a - 502;
        a = a - 503;
        a = a - 504;
        a = a - 505;
        a = a - 506;
        a = a - 507;
        a = a - 508;
        return a + 42;
    }
    public int second(int a, int b) {
        a = 500 - a;
        a = 501 - a;
        a = 502 - a;
        a = 503 - a;
        a = 504 - a;
        a = 505 - a;
        a = 506 - a;
        a = 507 - a;
        a = 508 - a;
        return a + 42;
    }
}
