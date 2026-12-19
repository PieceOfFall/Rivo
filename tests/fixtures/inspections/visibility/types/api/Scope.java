package api;
public class Scope {
    public void accept(Item item){}
    public Item consume(){return null;}
    public static class Nested {
        public Item expose;
    }
    public class Middle {
        public Item other;
    }
}

