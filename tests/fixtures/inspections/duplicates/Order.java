package tester;
public class Order {
    public int first(int a, int b) {
        a = a + 300;
        a = a + 301;
        a = a + 302;
        a = a + 303;
        a = a + 304;
        a = a + 305;
        a = a + 306;
        a = a + 307;
        a = a + 308;
        return a + 42;
    }
    public int second(int a, int b) {
        a = 300 + a;
        a = 301 + a;
        a = 302 + a;
        a = 303 + a;
        a = 304 + a;
        a = 305 + a;
        a = 306 + a;
        a = 307 + a;
        a = 308 + a;
        return a + 42;
    }
}
