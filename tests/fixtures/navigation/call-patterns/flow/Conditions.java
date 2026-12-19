package check;
class Hit {
    boolean test(){return true;}
    static class Entry<X> {X get(){return null;}}
}
class Miss {boolean test(){return false;}}
class Conditions {
    Miss p = new Miss();
    boolean nestedIf(Object x,boolean flag){if(!(x instanceof Hit p))if(flag)return false;else throw new Error();return p.test();}
    boolean branch(Object x,boolean flag){if(!(x instanceof Hit p))if(flag)return false;return p.test();}
    boolean nestedLoop(Object x){while(!(x instanceof Hit p)){while(x!=null){break;}x="";}return p.test();}
    boolean nestedSwitch(Object x){while(!(x instanceof Hit p)){switch(x.hashCode()){case 0: break;default: x="";}}return p.test();}
    boolean label(Object x){out:while(!(x instanceof Hit p)){while(x!=null){break out;}x="";}return p.test();}
    boolean labelIf(Object x){out:if(!(x instanceof Hit p))return true;return p.test();}
    boolean escape(Object x){out:if(!(x instanceof Hit p))break out;return p.test();}
    boolean labelledBlock(Object x){if(!(x instanceof Hit p)){out:{if(x==null)break out;return false;}}return p.test();}
    boolean infinite(Object x){if(!(x instanceof Hit p)){while(true){}}return p.test();}
    boolean infFor(Object x){if(!(x instanceof Hit p))for(;;){}return p.test();}
    boolean sync(Object x){if(!(x instanceof Hit p))synchronized(this){return true;}return p.test();}
    boolean abrupt(Object x){if(!(x instanceof Hit p))try {return true;}catch(Exception e){throw e;}return p.test();}
    boolean caught(Object x){if(!(x instanceof Hit p))try {return true;}catch(Exception e){}return p.test();}
    boolean cleanup(Object x){if(!(x instanceof Hit p))try {x=new Object();}finally {return false;}return p.test();}
    boolean field(Object x){if(x instanceof Hit p)return this.p.test()&&p.test();return false;}
    boolean overload(Object x){if(x instanceof Hit p){class Worker {boolean task(){return p.test();}}return new Worker().task();}return false;}
    boolean twice(Object x){if(x instanceof Hit p){if(x.hashCode()==0) return p.test();}else throw new Error();return p.test();}
    boolean guards(Object x){if(x!=null && x instanceof Hit p && p.test())return p.test();return p.test();}
    boolean either(Object x){if(x==null || !(x instanceof Hit p) || p.test())return p.test();return p.test();}
    boolean both(Object x){if(x instanceof Hit p & p.test())return p.test();return p.test();}
    boolean forAfter(Object x){for(;!(x instanceof Hit p);x=null){if(p.test())continue;}return p.test();}
    boolean doBody(Object x){do {if(p.test())return true;}while(x instanceof Hit p);return p.test();}
    boolean allCases(Object x){if(!(x instanceof Hit p))switch(x.hashCode()){case 0:return true;default:return false;}return p.test();}
}
