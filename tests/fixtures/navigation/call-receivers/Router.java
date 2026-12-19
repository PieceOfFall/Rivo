package check;
import java.util.function.Supplier;
class Ancestor {
    public String msg() { return "ancestor"; }
    String ping(){return "ping";}
}
interface Left<T> {
    default T msg(){return null;}
    default String side(){return "left";}
}
interface Right {
    default String msg(){return null;}
    default String side(){return "right";}
}
class Router extends Ancestor implements Left<String>, Right {
    public String msg(){return "child";}
    public String side(){return "child";}
    String left(){return Left.super.msg();}
    String right(){return Right.super.msg();}
    String base(){return super.msg();}
    String self(){return msg();}
    String explicit(){return this.msg();}
    String sideLeft(){return Left.super.side();}
    String sideRight(){return Right.super.side();}
    Supplier<String> refLeft(){return Left.super::msg;}
    Supplier<String> refRight(){return Right.super::msg;}
    Supplier<String> refBase(){return super::msg;}
    class Nested extends Ancestor {
        public String msg(){return "nested";}
        String nested(){return msg();}
        String outer(){return Router.this.msg();}
        String outerBase(){return Router.super.msg();}
        String fromSuper(){return super.msg();}
        Supplier<String> refOuterBase(){return Router.super::msg;}
    }
}
class Child extends Router {
    public String msg(){return "final";}
    String delegate(){return super.msg();}
}
class Other implements Left<String> {
    public String msg(){return Left.super.msg();}
}
class Dispatch {
    String viaLeft(Left<String> x){return x.msg();}
    String viaBase(Ancestor x){return x.msg();}
    String viaRouter(Router x){return x.msg();}
    String viaOther(Other x){return x.msg();}
    String viaRight(Right x){return x.msg();}
}
