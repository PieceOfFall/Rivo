package check;
public class Usages {
    private final String text="field";
    public boolean hit(Object value){
        return value instanceof String text && text.isEmpty();
    }
    private static class Holder{
        private String name;
        private String get(){return name;}
    }
    public String from(Object value){
        return value instanceof Holder holder ? holder.get() : "";
    }
}
