package vendor;

public class Step extends Parent {
    public Step check(String s) { return this; }
    public Step check(int n) { return this; }
    public Finish end() { return null; }
}
