package tester;
import com.google.errorprone.annotations.CanIgnoreReturnValue;
@CanIgnoreReturnValue
public class Owner {
    public int own(){return 1;}
    public void caller(){own();}
    public static class Nested {
        public int child(){return 2;}
        public void use(){child();}
    }
}
class Sub extends Owner {
    public int sub(){return 2;}
    public void call(){sub();}
}
@org.assertj.core.annotation.CanIgnoreReturnValue interface I{}
class Impl implements I {
    public int impl(){return 2;}
    public void use(){impl();}
}
