package check;
public class Chains {
  public static class Root<T> {
    public static class Stage<T, B extends Stage<T,B>> {
      public B supply(T value) {return null;}
      public T result(){return null;}
    }
  }
  public static class Alpha<A> extends Root<A> {
    public static class Branch<A> extends Stage<A, Branch<A>> {}
    public static <A> Branch<A> begin() {return new Branch<>();}
  }
  public static class Beta<A> extends Root<A> {
    public static class Branch<A> extends Root.Stage<A, Branch<A>> {}
    public static <A> Branch<A> begin() {return new Branch<>();}
  }
  public static class Gamma<A> extends Root<A> {
    public static class Other<A> extends Stage<A,Other<A>> {}
    public static <A> Other<A> begin() {return new Other<>();}
  }
  public static class Delta {
    public static <A> Root.Stage<A,?> begin() {return new Root.Stage<>();}
  }
  public static class Direct<A> extends Root.Stage<A,Direct<A>> {
    public static <A> Direct<A> begin(){return new Direct<>();}
  }
}
