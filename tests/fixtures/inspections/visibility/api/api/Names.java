package api;
import java.util.List;
import static api.Service.State;
public class Names {
    public static class Inner<T>{}
    private static class Box<T>{}
    public State active;
    public Names.Inner<String> nested;
    public Box<Hidden> dual;
    public List<Box<Hidden>> multi;
    public Hidden first,second;
    public static <T extends /* split */ Hidden & Runnable> void select(T arg) {}
    public api.Hidden[] full;
    public List<@Hint Hidden> annotated;
    public @Hint Hidden cast;
}
@java.lang.annotation.Target(java.lang.annotation.ElementType.TYPE_USE)
@interface Hint {}
