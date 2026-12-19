package check;
public class Bindings {
    public boolean matches(Object value){
        return value instanceof String text;
    }
    public boolean hit(Object value){
        return value instanceof String text && !text.isEmpty();
    }
    public boolean empty(Object value){
        if(value instanceof String text) return true;
        return value == null;
    }
    public int after(Object value){
        if(!(value instanceof String body)) throw new IllegalArgumentException();
        return body.length();
    }
    public int written(Object value){
        if(value instanceof String text) {
            text = "now";
            return text.length();
        }
        return -1;
    }
    public boolean cast(Object value){
        return value instanceof String && ((String)value).isEmpty();
    }
}
