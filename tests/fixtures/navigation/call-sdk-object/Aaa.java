package sample;
public class Aaa {
    Class<?> reified;
    Object any;
    Object id(){return any;}
    Class<?> type(){return getClass();}
    void aaaBoth(Class<?> x) { x.equals(null); any.equals(null); Aaa.class.equals(null); }
    void aaaOnly(Object x) { x.equals(this); }
    void aaaInline() { type().equals(Aaa.class); id().equals(null); }
    void aaaDonor(String x) { x.equals(any); type().equals(getClass()); }
    void aaaRepeated(Object x) { x.equals(null); any.equals(null); Aaa.class.equals(null); }
    void aaaSkip(Class<?> x) { x.equals(null); getClass().equals(x); }
    void aaaReference() { java.util.function.Predicate<Object> p = any::equals; }
    int aaaHash(Object x) {return x.hashCode();}
    int aaaWrong(Class<?> x) {return x.hashCode();}
    String aaaString(Object x){return x.toString();}
    boolean aaaImplicit() {return equals(null);}
    boolean aaaThis() {return this.equals(null);}
    <T extends Aaa> boolean aaaVariable(T v){return v.equals(null);}
}
