package tester;
public class Nested {
    int all(){return 1;}
    int both(){return 1;}
    int colliding(){return 1;}
    int relevant(){return 1;}
    int dead(){return 1;}
    int old(){return 1;}
    private int priv(){return 1;}
    int again(){again();return 1;}
    void use(){ all();both();colliding();relevant();old();priv(); }
    Object unknown(Missing value){value.both(); System.out.println(value.colliding());return value.relevant();}
    void unknown2(Missing value){value.dead();}
    public void refs(){
        Runnable r = this::old;
        Runnable s = this::all;
        java.util.function.Supplier<Integer> t = this::priv;
    }
}
