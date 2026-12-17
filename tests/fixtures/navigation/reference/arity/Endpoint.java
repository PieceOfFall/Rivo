package arity;
import java.util.Map;
class Endpoint {
    Endpoint(String a, int b, int c, int d, int e, int f, int g, int h) { flush(); }
    void seven(String a, int b, int c, int d, int e, int f, int g) { flush(); }
    void eight(String a, int b, int c, int d, int e, int f, int g, long last) { flush(); }
    void nine(Map<String, Integer> a, int b, int c, int d, int e, int f, int g, int h, int... tail) {
        flush();
    }
    void flush() {}
    void send(int a, int b, int c, int d, int e, int f, int g, long h) { flush(); }
    void send(int a, int b, int c, int d, int e, int f, int g, String h) { seven(h,1,2,3,4,5,6); }
    void run() {
        eight("hi",1,2,3,4,5,6,7);
        send(1,2,3,4,5,6,7,8L);
        send(1,2,3,4,5,6,7,"hi");
    }
}
