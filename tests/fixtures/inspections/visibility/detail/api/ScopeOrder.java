package api;
public class ScopeOrder {
    public class Pkg {
        private class S {}
        S pkgField;
        protected S exposed;
        public S open;
    }
    protected class Protected {
        public Pkg.S secret;
    }
    private static class Box<T> {}
    public Box<
        Failure> outer;
    public Box<Failure> @Hint [] records;
    @java.lang.annotation.Target(java.lang.annotation.ElementType.TYPE_USE)
    public @interface Hint {}
}
