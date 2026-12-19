package check;
public class Data {
    private String present="a";
    private String gone="b";
    private String stored="c";
    private String ordinary="d";
    private String close="e";
    public boolean one(Object x){return x instanceof String present && present.isEmpty() && this.present.isEmpty();}
    public boolean two(Object x){return x instanceof String gone && gone.isEmpty();}
    public boolean three(Object x){return x instanceof String stored && stored.isEmpty() || stored.isEmpty();}
    public boolean four(Object x){return ordinary.isEmpty();}
    public boolean five(Object x){return x instanceof String close || close.isEmpty();}
}
