package tester;
public final class Usage {
    public interface Named { String testNamed(); }
    private final Object unused = new Object() {
        public final void testUnused() {}
        public static void testStatic() {}
        public void testByName(int x) {}
        public void testByName(String x) {}
        public void testInternal() {}
        public void testMethodRef() {}
        public void testOtherCall(){ testByName("x"); testInternal(); }
        public Runnable ref = this::testMethodRef;
    };
    private final Runnable used = new Runnable() {
        public void run() {}
        public void testUnused2() {}
        public String toString(){ return "test"; }
    };
    private final Named named=new Named(){
        public String testNamed(){return "hello";}
    };
    public Named factory(){
        return new Named(){
            public String testNamed(){return "hello";}
        };
    }
    private final Named wrapped=(new Named(){
        public String testNamed(){return "hello";}
    });
    public static Object call(){
        class Local {
            public final void testLocal() {}
        }
        return new Local();
    }
    public static void use(){
        new Object() { public void testDirect() {} }.testDirect();
    }
    private final Object shadow = new Object(){
        public final void testVariable() {}
        void use(){ Runnable x=()->testVariable(); }
    };
}
