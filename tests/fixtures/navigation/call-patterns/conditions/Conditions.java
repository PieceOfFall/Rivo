package check;
class Hit {
    boolean test(){return true;}
    static class Entry<X> {X get(){return null;}}
}
class Miss {boolean test(){return false;}}
class Conditions {
    Miss p = new Miss();
    boolean yes(Object x) { if(x instanceof Hit p) return p.test();return false;}
    boolean no(Object x) { if(x instanceof Hit p) return true;else return p.test(); }
    boolean negative(Object x) { if(!(x instanceof Hit p)) return false;return p.test(); }
    boolean orElse(Object x) { if(!(x instanceof Hit p)) return p.test();else return p.test(); }
    boolean and(Object x) {return x instanceof Hit p && p.test();}
    boolean other(Object x) {return x instanceof Hit p || p.test();}
    boolean or(Object x) {return !(x instanceof Hit p) || p.test();}
    boolean inverted(Object x) {return !(x instanceof Hit p) && p.test();}
    boolean multi(Object x) {return x instanceof Hit p && p.test() && p.test();}
    boolean nested(Object x) {return !(!(x instanceof Hit p) || !p.test()) && p.test();}
    boolean choice(Object x) {return x instanceof Hit p ? p.test() : p.test();}
    boolean invertChoice(Object x) {return !(x instanceof Hit p) ? p.test() : p.test();}
    boolean guarded(Object x) {if(!(x instanceof Hit p) || !p.test()) throw new Error();return p.test();}
    boolean prior(Object x) {if(x instanceof Hit p) p.test();return p.test();}
    boolean priorNegative(Object x) {if(!(x instanceof Hit p)) p.test();return p.test();}
    boolean afterElse(Object x) {if(x instanceof Hit p) p.test();else return false;return p.test();}
    boolean block(Object x) {{if(!(x instanceof Hit p))return false;p.test();}return p.test();}
    boolean loop(Object x) {while(x instanceof Hit p) return p.test();return p.test();}
    boolean afterLoop(Object x) {while(!(x instanceof Hit p)) x=null;return p.test();}
    boolean broken(Object x) {while(!(x instanceof Hit p)) {if(x!=null) break; x=null;}return p.test();}
    boolean counted(Object x) {for(;x instanceof Hit p;p.test()){if(p.test())break;}return p.test();}
    boolean lambda(Object x) {if(x instanceof Hit p){java.util.function.BooleanSupplier f=()->p.test();return f.getAsBoolean();}return false;}
    boolean capture(Object x) {return x instanceof Hit.Entry<?> ce && ce.get().equals(x);}
    boolean array(Object x) {return x instanceof Hit[] p && p[0].test();}
    boolean repeated(Object x,Object y) {if(x instanceof Hit p)p.test();if(y instanceof Hit p)p.test();return p.test();}
    boolean direct(Object x) {return p.test();}
    boolean whileOut(Object x) {do {if(x==null)return false;} while(!(x instanceof Hit p));return p.test();}
}
