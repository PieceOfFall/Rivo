package tester;
public class GenericVoid {
    interface Act<T> {void invoke(T input);}
    interface Child extends Act<Integer> {}
    interface Get<T> {T invoke(Integer x);}
    interface Value extends Get<Integer> {}
    public int ret1(int x){return x;}
    public int ret2(int x){return x;}
    public int ret3(int x){return x;}
    public int ret4(int x){return x;}
    public void go() {
        Child x1 = this::ret1;
        Child x2 = i -> ret2(i);
        Value x3 = this::ret3;
        Value x4 = i -> ret4(i);
    }
}
