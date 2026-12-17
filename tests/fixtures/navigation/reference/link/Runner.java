package link;
class Parent {
    Parent() {}
    Parent(int n) {}
    Parent(String text) {}
}
class Sub extends Parent {
    Sub() { this("ok"); }
    Sub(String text) { super(text); }
    Sub(int number) { super(number); }
}
class Child extends Parent {
    Child(int n) {}
}
class Single extends Parent {
    Single(String value) { super(value); }
}
class Maker { Single other = null, item = new Single("ok"); }
class Runner {
    void build(){ new Sub(); new Child(3); }
}
