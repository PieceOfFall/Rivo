package api;
public class Owners {
    private class PrivateOwner {
        public class Middle {
            public Failure failure;
        }
    }
    public static class PublicOwner {
        private static class Leaf {}
        static Leaf item;
        static Leaf load(Leaf arg) {return arg;}
    }
    public void call(){
        class Local { public Failure api; }
        Object anonymous=new Object(){ public Failure api; };
    }
}
