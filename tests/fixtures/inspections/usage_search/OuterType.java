package tester;
abstract class OuterType<T> {
    abstract class Nested {
        abstract OuterType<T> enclosing();
        abstract void apply(T type);
    }
}
class ChildType<T> extends OuterType<T> {
    class Entry extends OuterType<T>.Nested {
        @Override ChildType<T> enclosing() {return ChildType.this;}
        @Override void apply(T value) {}
        void apply(int number) {}
    }
}
