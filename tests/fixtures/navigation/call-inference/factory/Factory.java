package check;
public class Factory {
    public static class Holder<V> {
        V element;
        public V read(){return element;}
        public Holder<V> write(V element){this.element=element;return this;}
        public <V> V pass(V element){return element;}
    }
    public static class Parent {
        public Parent base(){return this;}
    }
    public static class Child extends Parent {
        public Child child(){return this;}
    }
    public static class Other {
        public Other other(){return this;}
    }
    public static <V> Holder<V> make(){ return new Holder<>(); }
    public static <V> Holder<V> make(V value){return new Holder<>();}
    public static <V extends Parent> Holder<V> limited(){return new Holder<>();}
    public static <V> V convert(Object o){return null;}
    public static <V extends Parent> V tops(){return null;}
    public static <V extends Parent> V copy(V v){return v;}
    public static <K,V extends K> Holder<V> both(K value){return null;}
    public static <V> Holder<V> with(Holder<V> src){return src;}
    public static <V extends Parent> V[] array(){return null;}
    public static <V> Holder<Holder<V>> nested(){return null;}
    public static class Duplicate<V> {
        public <V> Holder<V> change(){return null;}
        public Holder<V> unchanged(){return null;}
    }
    public interface Needs {void needs();}
    public static class Combined extends Parent implements Needs {public void needs(){}}
    public static <V extends Parent & Needs> V multi(){return null;}
}
