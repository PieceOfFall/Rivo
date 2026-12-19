package check;
import java.util.List;
import java.util.Map;
import java.util.Map.Entry;
import java.util.Collections;
import java.util.ArrayList;
class Upper<S> {
    public void upper(S a) {}
    public void hidden(S value) {}
}
class Middle<K> extends Upper<String> {
    public void mid(K b) {}
}
class Concrete extends Upper<String> {
    @Override public void hidden(String value) {}
    /** {@link #hidden(String)} {@link #hidden(Object)} {@link #upper(String)} {@link #upper(Object)} {@link #upper()} */
    public void showDirect() {}
}
public class Links<T extends Number> extends Middle<Long> {
    public final String title="Title";
    public static final String APP="app";
    static final int SIZE=8+1;
    static final char CH='a';
    static final boolean OK=true;
    static final String Build=APP+"-"+SIZE;
    static int change=4;
    private Links() {}
    public Links(String text) {}
    public void call(List<String> a, Map<Integer,Object> b) {}
    public void any(List<String> list) {}
    public void array(String[] names) {}
    public void num(T... keys) {}
    public <F extends Number> void build(F... values) {}
    public void many(List<String>... options) {}
    public static class Inner {}
    public void take(Inner key) {}
    public void takeMap(Map.Entry key) {}
    /** {@link #upper(String)} {@link #upper(Object)} {@link #mid(Long)} {@link #mid(Object)} {@link #mid} */
    public void showGenerics() {}
    /** {@link #array(String...)} {@link #array(java.lang.String[])} {@link #build(Number[])} {@link #build(Object[])} {@link #num} {@link #many} */
    public void showVarargs() {}
    /** {@link #call(List,Map)} {@link #call(List<String>,Map<Integer,Object>)} {@link #call(java.util.List,java.util.Map)} {@link #any(List<String>)} {@link #any(List<Integer>)} {@link #any(List)} */
    public void showRaw() {}
    /** {@link #Inner} {@link Links#Inner} {@link Links.Inner} {@link #take(Inner)} {@link #take(Links.Inner)} {@link #take(check.Links.Inner)} {@link Entry} {@link Map.Entry} {@link #takeMap(Entry)} */
    public void showNested() {}
    /** {@link #Links} {@link #Links()} {@link Links#Links(String name)} {@link Links#Links(int)} {@link Links#none()} {@link check.Links#title} {@link Links#toString()} */
    public void showSelf() {}
    /** {@link T} {@link #num(T...)} {@link #num(Number[])} {@link #num(Number...)} {@link #num(Object[])} {@link #num(java.lang.Number...)} */
    public void showType() {}
    /** {@link java.lang.String#valueOf} {@link String#copyValueOf} {@link java.lang.String#format(String, Object[])} {@link java.lang.String#format} {@link String#notThere} */
    public void showPlatform() {}
    /** {@value #APP} {@value #SIZE} {@value #CH} {@value #OK} {@value #Build} {@value #title} {@value #change} {@value #missing} {@value} */
    public void showValue() {}
    /** {@value java.lang.Integer#MAX_VALUE} {@value java.lang.Math#PI} {@value java.lang.Boolean#TRUE} {@value String#CASE_INSENSITIVE_ORDER} */
    public void showConst() {}
    /** See {@link java.util} {@link java.base/java.lang.String} {@link bad#x bad} {@link Unresolved#x} {@link String#nope(Object)} {@link #missing(java.lang.String)} {@linkplain #missing() abc}. */
    public void showMissing() {}
    /** {@link java.util.Map#put(Object key,Object value)} {@link Map#get(java.lang.Object o)} {@link #call(List list,Map map)} {@link #take(Inner key)} */
    public void showArguments() {}
    /** {@link List<String>} {@link List<String>#get(int)} {@link ArrayList#stream()} {@link Collections#emptyList} {@link java.util.ArrayList#get(int)} */
    public void showTyped() {}
    /** {@link #array(String[]) custom <b>label</b>} {@linkplain String <b>plain</b>} {@link String abc   xyz} {@link String &lt;x&gt;} */
    public void showLabels() {}
}
