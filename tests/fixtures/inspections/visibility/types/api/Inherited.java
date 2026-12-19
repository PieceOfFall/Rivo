package api;
public class Inherited extends Parent {
    public Member inherited;
    public Parent.Member full;
    public Inherited.Member inheritedFull;
    public class Inner extends Parent {
        public Child inherited;
        public class Child {}
    }
    public static class Member {}
}
class Parent {
    protected static class Member {}
    static class Child {}
}
