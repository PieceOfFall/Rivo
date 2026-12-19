package tester;
import java.util.function.*;
public class Returns {
    interface Callback { void perform(); }
    interface Generic<X> { X request(); }
    void register(Callback cb){cb.perform();}
    void consume(IntSupplier s){s.getAsInt();}
    void pass(Runnable task){task.run();}
    void act(IntConsumer task){task.accept(0);}
    void target(Supplier<Integer> s){s.get();}
    public int standalone() {return 1;}
    public void usestandalone(int i) { standalone(); }
    public int stored() {return 1;}
    public void usestored(int i) { int k = stored(); }
    public int mixed() {return 1;}
    public void usemixed(int i) { mixed(); System.out.println(mixed()); }
    public int init() {return 1;}
    public void useinit(int i) { for (init();i<1;i++) {} }
    public int step() {return 1;}
    public void usestep(int i) { for (;i<1;step()) {i++;} }
    public int stepfirst() {return 1;}
    public void usestepfirst(int i) { for (;i<1;stepfirst(),i++) {} }
    public int condition() {return 1;}
    public void usecondition(int i) { for (;condition()<1;i++) {} }
    public int caseone() {return 1;}
    public void usecaseone(int i) { switch(i){case 1 -> caseone();} }
    public int caseexpr() {return 1;}
    public void usecaseexpr(int i) { int j = switch(i){default -> caseexpr();}; }
    public int blockexpr() {return 1;}
    public void useblockexpr(int i) { int x = switch(i){default -> {blockexpr(); yield 1;}}; }
    public int lam() {return 1;}
    public void uselam(int i) { Runnable r = () -> lam(); r.run(); }
    public int lsup() {return 1;}
    public void uselsup(int i) { IntSupplier r= () -> lsup(); r.getAsInt(); }
    public int lamarg() {return 1;}
    public void uselamarg(int i) { pass(() -> lamarg()); }
    public int lsuparg() {return 1;}
    public void uselsuparg(int i) { consume(() -> lsuparg()); }
    public int lamlocal() {return 1;}
    public void uselamlocal(int i) { register(() -> lamlocal()); }
    public int method() {return 1;}
    public void usemethod(int i) { Runnable r = this::method; r.run(); }
    public int methodarg() {return 1;}
    public void usemethodarg(int i) { pass(this::methodarg); }
    public int sup() {return 1;}
    public void usesup(int i) { IntSupplier r= this::sup; r.getAsInt(); }
    public int suparg() {return 1;}
    public void usesuparg(int i) { consume(this::suparg); }
    public int methodlocal() {return 1;}
    public void usemethodlocal(int i) { register(this::methodlocal); }
    public int generic() {return 1;}
    public void usegeneric(int i) { Generic<Integer> r = this::generic; r.request(); }
    public int wrapped() {return 1;}
    public void usewrapped(int i) { target(() -> (wrapped())); }
    public int lamblock() {return 1;}
    public void uselamblock(int i) { pass(() -> {lamblock();}); }
    public int referenceplus() {return 1;}
    public void usereferenceplus(int i) { referenceplus(); consume(this::referenceplus); }
    public int mixedref() {return 1;}
    public void usemixedref(int i) { mixedref(); pass(this::mixedref); }
    public static int staticref() {return 1;}
    public void usestaticref(int i) { pass(Returns::staticref); }
    private int priv() {return 1;}
    public void usepriv(int i) { priv(); }
     int pack() {return 1;}
    public void usepack(int i) { pack(); }
    protected int prot() {return 1;}
    public void useprot(int i) { prot(); }
    public Returns builder() {return this;}
    public void usebuilder(int i) { builder(); }
    public Returns alloc() {return new Returns();}
    public void usealloc(int i) { alloc(); }
    public int getThing() {return 1;}
    public void usegetThing(int i) { getThing(); }
    public int lambdaInt() {return 1;}
    public void uselambdaInt(int i) { act(v -> lambdaInt()); }
    public int assign() {return 1;}
    public void useassign(int i) { Runnable r; r = () -> assign(); r.run(); }
    public int cast() {return 1;}
    public void usecast(int i) { Object o=(Runnable) this::cast; }
    public int recursive(){recursive();return 0;}
    public int noUsage(){return 0;}
    public int otherFile(){return 0;}
}
