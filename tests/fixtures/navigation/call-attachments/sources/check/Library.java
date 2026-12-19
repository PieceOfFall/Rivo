package check;
public class Library {
    public static void hit(long n){}
    public static void hit(String s){}
    public static void supplement(){}
    public void same(Other x){}
    public void raw(java.util.List<Integer> list){}
    public static class Nested {
        public static int number(){return 3;}
    }
    public static int call(){return Nested.number();}
    public void another(){hit(2);}
    public static void documented(){hit("text");}
    public static void compiled(){hit("ok");}
}
class Other{}
