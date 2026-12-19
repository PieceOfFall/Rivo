package check;
public class More {
    private int init;
    private int ctor;
    private int stored=5;
    private int later;
    private int inField=5;
    private int v=inField;
    private String inBlock="x";
    private int literal=1+2;
    private static int st=1;
    private final int fixed=1;
    private static final int CONST=2;
    public More(int value){ctor=value;System.out.println(ctor+stored);later=value;}
    {init=1;System.out.println(init+inBlock);}
    public int value(){return literal+fixed+st+CONST+v+later;}
}