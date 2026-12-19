package api;
public class Suppress {
    static final String ID="ClassEscapesDefinedScope";
    /** @noinspection ClassEscapesDefinedScope */
    public Item byDoc;
    @SuppressWarnings(ID)
    public Item byVariable;
    @SuppressWarnings("ClassEscapes"+"DefinedScope")
    public Item byExpression;
    @SuppressWarnings({"unchecked","ClassEscapesDefinedScope"})
    public Item byArray;
    @SuppressWarnings("all")
    public Item byAll;
    public void accept(@SuppressWarnings("ClassEscapesDefinedScope") Item in,
         Item other, @SuppressWarnings("ClassEscapesDefinedScope") Item... rest){}
    public void outer(){
        //noinspection ClassEscapesDefinedScope
        class Local{public Item local;}
    }
}
