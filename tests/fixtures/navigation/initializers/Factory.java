package sample;
class Factory {
    static int take(int value) { return value; }
    static int take(String value) { return 0; }
}
class Example {
    static final int COUNT = Factory.take(1);
    static int nested = Factory.take(Factory.take(2));
    static int wrong = Factory.take("not an int");
    static java.util.function.IntSupplier lazy = () -> Factory.take(3);
    static { Factory.take(4); }
    int item = Factory.take(5);
    { Factory.take(6); }
    Example(){ Factory.take(7); }
    Example(int ignored) { Factory.take(8); }
    void regular(){ Factory.take(9); }
}
class OnlyBlock {
    { Factory.take(10); }
}
