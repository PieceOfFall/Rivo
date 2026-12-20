package check;
import java.util.stream.IntStream;
import java.util.List;
public abstract class Series {
    /** Items:<ul><li>One</li><li>Two</li></ul>End. */
    public abstract int items();
    /** Items:
     * <ul>
     * <li>First {@code count}, yes.</li>
     * <li>Second <b>bold</b> value
     *   <ol start="4"><li>Blue<li>Green</ol>
     * </li>
     * </ul>
     * Tail.
     */
    public abstract void nested();
    /** <ol><li>Bold<li>Italic</ol> */
    public abstract void start();
    /** One <ul class="abc"><li>Only</li></ul> */
    public abstract void end();
    /** Code:<pre>x</pre>. */
    public abstract void pre();
    /** Code: <pre>x</pre> after. */
    public abstract void preSpace();
    /** Example.
     * <pre>
     *     a   = 1;
     *     b   = 2;
     * </pre>.
     */
    public abstract void preLines();
    /** Before<pre>hi</pre>after. */
    public abstract void preInline();
    /** See {@link #build}, {@link #build(String[])}, {@link IntStream#of(int[])}. */
    public abstract void links();
    /** Builds an item. */
    public abstract void build(String... labels);
    /** {@link #seek}, {@link #seek(String)}, {@link #seek(long)}. */
    public abstract void overload();
    public abstract void seek(String key);
    public abstract void seek(long n);
    /** Type {@link java.util.List} and {@link java.util.Set}. */
    public abstract java.util.Set<String> keys(java.util.List<String> src);
    /** For {@code <ul><li>one</li></ul>} and &lt;li&gt;. */
    public abstract void literal();
    /** Hello <p>sample</p><ul><li><p>One</p></li><li>Two</li></ul><p>Next.</p> */
    public abstract void para();
    /** A list.
     * @return values <ul><li>a</li><li>b</li></ul>
     */
    public abstract List<String> values();
    /** <ul><li>{@link String} is text<li><code>S</code> letter<li>a  <i>test</i></ul> */
    public abstract void marks();
    /** <ul><li>outer<ol><li>a<li>b</ol>rest<li>second</ul> END */
    public abstract void inner();
    /** Hello<pre>{@code a &lt; b}</pre>! */
    public abstract void fenced();
    /** text
     * @since 2
     */
    public abstract void beforePlain();
    /** <p>text</p>
     * @since 2
     */
    public abstract void beforeParagraph();
    /** text<br>
     * @since 2
     */
    public abstract void beforeBreak();
    /** text<br><br>
     * @since 2
     */
    public abstract void beforeTwice();
    /** <ul><li>item</li></ul>
     * @since 2
     */
    public abstract void beforeList();
    /** <ol><li>item</li></ol>
     * @since 2
     */
    public abstract void beforeOrdered();
    /** <blockquote>text</blockquote>
     * @since 2
     */
    public abstract void beforeQuote();
    /** <pre>text</pre>
     * @since 2
     */
    public abstract void beforePre();
    /** <pre>{@code value}</pre>
     * @since 2
     */
    public abstract void beforeCode();
    /** <table><tr><td>value</td></tr></table>
     * @since 2
     */
    public abstract void beforeTable();
    /** <ul><li>item</li></ul>after
     * @since 2
     */
    public abstract void beforeTrailing();
    /**
     * @since 2
     */
    public abstract void beforeEmpty();
}
