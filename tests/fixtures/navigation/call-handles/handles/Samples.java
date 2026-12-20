package handles;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodHandles.Lookup;
import java.lang.invoke.MethodType;
import static java.lang.invoke.MethodType.methodType;
class Base {
    public int read() {return 0;}
    public String echo(String s) {return s;}
    public String pick(String s) {return s;}
    public String pick(int n) {return null;}
    public static long wide(int n) {return n;}
    private long hidden(){return 1;}
}
class Child extends Base {
    public int read(){return 1;}
}
class Unrelated {public int read(){return 1;}}
/** {@link Base#read()} */
class Samples {
    static final Lookup L = MethodHandles.publicLookup();
    static final String NAME="read";
    static {
        try {
             L.findVirtual(Base.class, "read", MethodType.methodType(int.class));
        } catch (Exception ignored) {}
    }
    void direct() throws Exception { L.findVirtual(Base.class, "read", methodType(int.class)); }
    void typed(Lookup l) throws Exception { l.findVirtual(Child.class, "read", methodType(int.class)); }
    void constant() throws Exception { L.findVirtual(Base.class, NAME, methodType(int.class)); }
    void simple() throws Exception { L.findVirtual(Base.class, "echo", methodType(String.class,String.class)); }
    void returned() throws Exception { L.findVirtual(Base.class, "read", methodType(String.class)); }
    void absent() throws Exception { L.findVirtual(Base.class, "read", methodType(int.class,boolean.class)); }
    void parameter(MethodType type) throws Exception { L.findVirtual(Base.class, "read", type); }
    void foreign() throws Exception { L.findVirtual(Unrelated.class, "read", methodType(int.class)); }
    void special() throws Exception { L.findSpecial(Base.class, "read", methodType(int.class), Base.class); }
    void stat() throws Exception { L.findStatic(Base.class, "wide", methodType(long.class,int.class)); }
    void wrong() throws Exception { L.findStatic(Base.class, "read", methodType(int.class)); }
    void privateRef() throws Exception { L.findVirtual(Base.class, "hidden", methodType(long.class)); }
    void numeric() throws Exception { L.findVirtual(Base.class, "pick", methodType(String.class, int.class)); }
    void textual() throws Exception { L.findVirtual(Base.class, "pick", methodType(String.class, String.class)); }
    void bad() throws Exception { L.findVirtual(Base.class, "pick", methodType(int.class, String.class)); }
    void any(MethodType type) throws Exception { L.findVirtual(Base.class, "pick", type); }
    void twisted() throws Exception { L.findVirtual(Child.class, "pick", methodType(String.class, int.class)); }
    void mirror() throws Exception { Base.class.getMethod("read"); }
    void reference(Base b) {b.read();}

    void directLookup() throws Exception {MethodHandles.lookup().findVirtual(Base.class,"read",methodType(int.class));}
    void localLookup() throws Exception {Lookup l=MethodHandles.publicLookup(); l.findVirtual(Base.class,"read",methodType(int.class));}
    void localClass() throws Exception {Class<?> cls=Base.class; L.findVirtual(cls, "read", methodType(int.class));}
    void classForName() throws Exception {L.findVirtual(Class.forName("handles.Base"), "read", methodType(int.class));}
    void localType() throws Exception {MethodType type=methodType(String.class,int.class); L.findVirtual(Base.class,"pick",type);}
    void arrayType() throws Exception {L.findVirtual(Base.class,"pick",methodType(String.class,new Class[]{int.class}));}
    void listType() throws Exception {L.findVirtual(Base.class,"pick",methodType(String.class,java.util.List.of(int.class)));}
    void typeType() throws Exception {L.findVirtual(Base.class,"pick",methodType(String.class,methodType(void.class,int.class)));}
    void parameterType() throws Exception {L.findVirtual(Base.class,"pick",methodType(String.class,boolean.class));}
    void repeated() throws Exception { L.findVirtual(Base.class,"read",methodType(int.class)); L.findVirtual(Base.class,"read",methodType(int.class)); }
    void mistyped(Spoof l) {l.findVirtual(Base.class,"read",methodType(int.class));}
    void fake() {new Spoof().findVirtual(Base.class,"read",methodType(int.class));}
    void wrongStatic() throws Exception {L.findVirtual(Base.class, "wide", methodType(long.class,int.class));}
    void wrongOther() throws Exception {L.findSpecial(Base.class, "wide", methodType(long.class,int.class),Base.class);}
}
class Spoof {
    void findVirtual(Class<?> owner, String method, MethodType descriptor) {}
}
