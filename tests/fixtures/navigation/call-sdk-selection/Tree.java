package sample;
public final class Tree {
    public interface Origin<E> { int amount(); }
    public interface Side<E> extends Origin<E> { int amount(); }
    public interface Mid<E> extends Origin<E> { int amount(); }
    public interface Deep<E> extends Mid<E> {}
    public interface Dual<E> extends Origin<E>, Deep<E> {}
    public interface Reverse<E> extends Deep<E>, Origin<E> {}
    public abstract static class Abstract<E> implements Origin<E> {
        public abstract int amount();
        int base() {return amount();}
        int explicitBase() {return this.amount();}
    }
    public abstract static class Inherit<E> extends Abstract<E> {}
    public abstract static class Mixed<E> extends Inherit<E> implements Side<E> {
        int plain() {return amount();}
        int same(Mixed<E> c) {return this.amount()+c.amount()+amount();}
        int explicit(){return this.amount();}
    }
    public abstract static class More<E> extends Mixed<E> {
        public int amount(){return 3;}
        int sub() {return amount();}
    }
    public static class Uses {
        int side(Side<String> a){return a.amount();}
        int rev(Reverse<Integer> a){return a.amount();}
        int revok(Reverse<String> a){return a.amount();}
        int ok(Dual<String> a){return a.amount();}
        int dual(Dual<Integer> a){return a.amount();}
        int mid(Mid<String> a){return a.amount();}
        int typed(Deep<String> a){return a.amount();}
        int root(Origin<Integer> a){return a.amount();}
        int mixed(Mixed<String> a){return a.amount();}
        int parent(Abstract<String> a){return a.amount();}
        int both(Abstract<String> a,Abstract<Integer> b){return b.amount()+a.amount();}
        int combo(Origin<Double> r,Side<String> s,Mid<Integer> m){return s.amount()+r.amount()+m.amount();}
        <T extends Mid<String>> int bound(T x){return x.amount();}
    }
}
