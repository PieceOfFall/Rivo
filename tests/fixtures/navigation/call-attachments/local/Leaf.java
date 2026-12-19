package local;
import foreign.*;
class Leaf extends Frame {
    public int measure() {return 5;}
    public void put(String arg) {}
    protected void finish() {}
    public void close(){ reset(); }
    public void delegate(){ super.close(); }
    public int self(){return measure();}
    public int external(){return Library.evaluate(this);}
}
class Sibling extends Frame {
    public int measure(){return 12;}
    public void put(String arg) {}
    protected void finish(){}
    public int sampleOther(){return measure();}
}
class Use {
    int viaInterface(Metric<String> m){return m.measure();}
    int viaParent(Frame m){return m.measure();}
    int viaLeaf(Leaf m){return m.measure();}
    int viaBuiltin(BuiltIn m){return m.measure();}
    int viaSibling(Sibling m){return m.measure();}
    void putAny(Metric<String> m){m.put("v");}
    void putLeaf(Leaf m){m.put("v");}
    void putParent(Frame m){m.put("v");}
    void close(Frame m){m.close();}
    void direct(Leaf m){m.close();}
    void local(Leaf m){m.check();}
}
