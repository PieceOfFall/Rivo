package tester;
interface Applies<X> {
    void applyValue(X x);
    default void defaultValue(int arg) {}
}
class Middle<T> implements Applies<T> {
    @Override public void applyValue(T x) {}
}
class FinalType extends Middle<String> {
    @Override public void applyValue(String name) {}
    public void applyValue(int n) {}
}
class ExampleBase {
    public void work(int val) {}
    public void placeholder(int value) {}
    public static void inherited(int num) {}
}
interface Bridge {void work(int val);}
class ExampleChild extends ExampleBase implements Bridge {
    public static void inherited(int num) {}
}
