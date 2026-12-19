package sample;
public class Family {
    public interface Origin<T> { int amount(); }
    public interface Mid<T> extends Origin<T> { int amount(); }
    public interface Branch<T> extends Mid<T> {}
    public abstract static class Common<T> implements Branch<T> {
        public abstract int amount();
        int self() {return amount();}
        int throughThis() {return this.amount();}
    }
    public abstract static class Sibling<T> extends Common<T> {
        int bare() {return amount();}
        int explicit() {return this.amount();}
        int both(Sibling<T> other) {return this.amount()+other.amount()+amount();}
    }
    public abstract static class Override<T> extends Common<T> {
        public int amount(){return 0;}
        int shadow(){return amount();}
    }
    public static class Use {
        int root(Origin<Integer> x){return x.amount();}
        int mid(Mid<String> x){return x.amount();}
        int wrong(Mid<Integer> x){return x.amount();}
        int any(Mid<?> x){return x.amount();}
        int branch(Branch<String> x){return x.amount();}
        int other(Branch<Integer> x){return x.amount();}
        int generic(Branch<?> x){return x.amount();}
        int parent(Common<String> x){return x.amount();}
        int base(Common<?> x){return x.amount();}
        int sibling(Sibling<String> x){return x.amount();}
        int subclass(Override<?> x){return x.amount();}
        <E extends Mid<String>> int param(E x){return x.amount();}
        <E extends Origin<String>> int rootParam(E x){return x.amount();}
        <E extends Branch<String>> int bound(E x){return x.amount();}
        int many(Mid<String> a, Mid<Integer> b){return a.amount()+b.amount();}
    }
}
