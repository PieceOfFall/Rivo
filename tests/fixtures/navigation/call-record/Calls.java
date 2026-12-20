package chain;
class Root { int sum() {return 1;} }
class Child extends Root { @Override int sum() {return 2;} }
class Other { int sum() {return 3;} }
record Box<T extends Root>(T item) {
    int inside() { return item.sum(); }
    int qualified() { return this.item.sum(); }
    int shadow(Other item) { return item.sum(); }
    int read(Box<Child> peer) { return peer.item.sum(); }
    int accessor() { return item().sum(); }
    static class Nested {
        int check(Box<Root> peer) { return peer.item.sum(); }
    }
}
class Outside { int read(Box<Child> peer) { return peer.item().sum(); } }
