package api;
import java.util.List;
import qualified.*;
public class Published {
    static class Local {}
    private static class Private {}
    public static class Scope {
        private static class Nested {}
        public static class Container<T> {}
    }
    Private process(Private arg) {return arg;}
    public Private method(Private arg) {return arg;}
    public Scope.Nested field;
    public Scope.Container<Local> unwrap(Scope.Container<Local> arg){return arg;}
    public @Deprecated Local outer;
    public External viaWildcard;
    public Local @Tag [] array;
    public <T extends Local & Runnable> void use(T arg) throws Failure {}
    public Local varargs(Local... arg){return null;}
    @SuppressWarnings("ClassEscapesDefinedScope")
    public Local byID;
    @SuppressWarnings("ClassEscapesItsScope")
    public Local byKey;
    //noinspection ClassEscapesDefinedScope
    public Local byComment;
    @SuppressWarnings("ClassEscapesDefinedScope")
    Private bySuppress;
    public Local a,b;
    public java.util.Map<Local, Scope.Container<Local>> multiline(
       Local arg,
       Private other) throws Failure {return null;}
    public <P extends Comparable<P>> void ok(P input){}
    public List<Local> value(){return null;}
    public void body() {Local var=new Local();}
    public static class Full<T>{
        public class Part {}
    }
    public Full<Local>.Part variable;
}
@java.lang.annotation.Target(java.lang.annotation.ElementType.TYPE_USE)
@interface Tag {}
class Failure extends Exception {}
