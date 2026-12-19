package api;
import java.util.List;
public class Decorated {
    private static class Impl<T> { private class Inner{} }
    public Impl<@Tag Item> one;
    public Impl</* ok */ Item> two;
    public Impl<Item>.@Tag Inner nested;
    public Impl<Item> . Inner left;
    public @Tag Item @Tag [] array;
    public Impl<                                                                                                        Item> longName;
    public Impl<List<List<List<List<List<List<List<List<List<List<List<List<List<List<List<List<List<List<List<List<List<List<List<Item>>>>>>>>>>>>>>>>>>>>>>>> levels;
}
@java.lang.annotation.Target(java.lang.annotation.ElementType.TYPE_USE)
@interface Tag {}
