class Promotions {
    void mark(int value) {}
    void mark(long value) {}
    void mark(float value) {}
    void mark(double value) {}
    void mark(String value) {}
    void mark(boolean value) {}
    void run(byte small, int i, Long boxed, float ratio, double rate, boolean ok) {
        mark(small + i);
        mark(small + boxed);
        mark(boxed * ratio);
        mark(small + ratio / rate);
        mark("id:" + i + boxed);
        mark(i < rate && ok);
        mark(small << boxed);
        mark(-small);
        mark(!ok);
        mark(i & boxed);
    }
}
