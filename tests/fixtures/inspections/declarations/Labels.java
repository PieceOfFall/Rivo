package tester;
import java.util.List;
import java.util.Map;
public class Labels<T> {
    public void matrix(Map<String, List<? super T>>[] items, List<?>... more) {}
    private void upper(List<? extends Object> first, Map<?,?> second) {}
    public void aritySeven(int a, byte b, char c, String d, double e, float f, T g) {}
    public void arityEight(int a, byte b, char c, String d, double e, float f, T g, int h) {}
    public void named(T t, java.util.AbstractMap.SimpleEntry<T, String> entry) {}
    public <String> void shadow(String t, java.lang.String name) {}
}
