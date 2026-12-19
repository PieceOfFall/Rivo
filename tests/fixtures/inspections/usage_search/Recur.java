package tester;
public class Recur {
    public Recur self() {return this;}
    public int recursive(int x) {return recursive(x);}
    private int again(int x) {return 1+again(x);}
    static class Nested {private int f;}
    private class Inner {private int g;}
    private interface Operation {void check();}
    interface Flag {String name();}
}
