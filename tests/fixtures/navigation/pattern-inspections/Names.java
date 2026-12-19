package check;
public class Names {
    private final String text="field";
    public boolean miss(Object value){
        return value instanceof String text || !text.isEmpty();
    }
    public boolean self(Object value){
        if(value instanceof String text) return this.text.isEmpty();
        return false;
    }
    public boolean same(Object value){
        if(value instanceof String text) return text.isEmpty();
        if(value instanceof Boolean text) return text.booleanValue();
        return !text.isEmpty();
    }
    public boolean both(Object value){
        return value instanceof String text ? text.isEmpty() : this.text.isEmpty();
    }
}
