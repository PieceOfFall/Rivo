package check;
class Holder {
    static int value(){return 7;}
    int normal(){return value();}
    int implicit(){class Worker { int read(){return value();}}return new Worker().read();}
    int explicit(){class WithCtor {
        WithCtor(int v){value();}
        int read(){return value();}
    }
    return new WithCtor(value()).read();}
    int unused(){ class Idle {int run(){return value();}}return 0;}
    int inside(){ class In {
        int field=value();
        {value();}
        int run(){return value();}
        class Nested {int other(){return value();}}
    }
    return new In().run();}
    int block(){ class Parent { int run(){return value();} }
        class Child extends Parent { int run(){ return super.run()+value(); } }
        return new Child().run();
    }
    int mixed(){ class Defined { int hit(){return value();} }
        return new Defined(){int hit(){return value();}}.hit();
    }
    void same(java.util.Date a){value();}
    void same(java.sql.Date b){value();value();}
    void both(){same((java.util.Date)null);same((java.sql.Date)null);}
}
