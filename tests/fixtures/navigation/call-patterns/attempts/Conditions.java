package check;
class Hit {
    boolean test(){return true;}
    static class Entry<X> {X get(){return null;}}
}
class Miss {boolean test(){return false;}}
class Conditions {
    Miss p = new Miss();
    boolean returned(Object x){if(!(x instanceof Hit p))try{return true;}catch(Exception e){return false;}return p.test();}
    boolean declared(Object x){if(!(x instanceof Hit p))try{throw new Exception();}catch(Exception e){return false;}return p.test();}
    boolean rethrow(Object x){if(!(x instanceof Hit p))try{return true;}catch(RuntimeException e){throw e;}return p.test();}
    boolean throwNew(Object x){if(!(x instanceof Hit p))try{return true;}catch(Exception e){throw new IllegalStateException(e);}return p.test();}
    boolean region(Object x){if(!(x instanceof Hit p)){try{return true;}catch(Exception e){throw e;}}return p.test();}
    boolean full(Object x){if(!(x instanceof Hit p))try{return true;}catch(Exception e){throw e;}finally{}return p.test();}
    boolean last(Object x){if(!(x instanceof Hit p))try{return true;}finally{}return p.test();}
    boolean lastExpression(Object x){if(!(x instanceof Hit p))try{return true;}finally{x.hashCode();}return p.test();}
    boolean partial(Object x){if(!(x instanceof Hit p))try{x.hashCode();}catch(Exception e){throw e;}return p.test();}
    boolean bothThrow(Object x){if(!(x instanceof Hit p))try{throw new Error();}catch(Exception e){throw e;}return p.test();}
    boolean assignment(Object x){if(!(x instanceof Hit p))try{x.hashCode();return false;}catch(Exception e){return false;}return p.test();}
    boolean assignCatch(Object x){if(!(x instanceof Hit p))try{x.hashCode();return false;}catch(Exception e){x.hashCode();return true;}return p.test();}
    boolean simple(Object x){if(!(x instanceof Hit p))throw new Error();return p.test();}
    boolean inside(Object x){try{if(!(x instanceof Hit p))throw new Error();return p.test();}catch(Exception e){return p.test();}}
}
