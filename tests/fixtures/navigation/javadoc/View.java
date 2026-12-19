package check;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.stream.IntStream;
interface Generic<X> {
    void accept(X thing);
}
public abstract class View implements Generic<String> {
    public static final String VERSION="X";
    public static final int FLAG=3;
    public int both;
    public void both() {}
    public void ping(Object key) {}
    public void ping(String key) {}
    public static class Nested {
        /** {@link #ping} {@link View#ping(String)} {@link check.View} {@link View.Nested} {@link View.Nested#showInner()} */
        public void showInner() {}
    }
    /** {@link #accept} {@link #accept(String)} {@link #accept(Object)} */
    public void showInherited() {}
    /** {@link #both} {@link #both()} {@link #Nested} {@link View.Nested} {@link #View()} {@link #missing} */
    public void showSimple() {}
    /** {@value #VERSION} {@value View#FLAG} {@value #both} */
    public void showValues() {}
    /** {@link #ping(java.lang.String)} {@link #ping(java.lang.Long)} {@link #ping(String key)} {@link #ping} {@link #ping(Object)} */
    public void showParams() {}
    /** {@link IntStream#of} {@link IntStream#of(int...)} {@link IntStream#of(int[])} {@link IntStream#of(int)} {@link IntStream#of(boolean)} */
    public void showJdk() {}
    /** {@link java.util.ArrayList#stream()} {@link ArrayList#size} {@link java.util.List#add(Object)} {@link List#get} {@link List#EMPTY} */
    public void showList() {}
    /** {@link java.util.List} {@link java.util.Map.Entry} {@link java.util.Set} {@link java.util.Arrays#asList} {@link java.lang.Math#PI} */
    public void showShort() {}
    /** {@link List#of} {@link List#of(Object[])} {@link List#of(Object...)} {@link Map#put(Object, Object)} */
    public void showMany() {}
    /** {@link #ping(String) name label} {@linkplain #ping(String)} {@link java.lang.NoSuchClass#unknown value} {@link #wrong(int) title} */
    public void showLabels() {}
    /** test {@literal <b>XX</b>} {@code a < b && <em>abc</em>} &lt;ok&gt;. */
    public void showCode() {}
    /** x <ul><li>one<p>two</p>third<li>new</ul> y <ol start="2"><li>ok</ol>! */
    public void showLists() {}
    /** hi<pre>  already  </pre>  after <pre>again</pre> ok */
    public void showPre() {}
}
