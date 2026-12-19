package check;
public class Library {
    public static void hit(int n){}
    public static void hit(String s){}
    public static void missing(){}
    public void same(String x){}
    public void raw(java.util.List<String> list){}
    public static class Nested {
        public static int number(){return 3;}
    }
    public static int call(){return Nested.number();}
    public void another(){hit(2);}
    public static void compiled(){missing();}
}