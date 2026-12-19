package tester;
public class Private {
    private int self(){self();return 1;}
    public int also(){also();return 1;}
    int pkg(){pkg();return 1;}
    private int mutual(){mutual2();return 1;}
    private int mutual2(){mutual();return 1;}
    public int setUp(){return 2;}
    protected int tearDown(){return 3;}
    static int suite(){return 4;}
    void use(){ setUp();tearDown();suite(); }
}
