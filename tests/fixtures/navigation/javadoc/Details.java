package check;
public class Details {
    /** Title.
     * @deprecated old
     * @deprecated early
     * @serialField a field
     * @serial x
     * @serialData y
     * @param value one
     * @param value two
     * @return A
     * @return B
     * @param ignored ghost
     * @throws Exception First
     * @throws Exception Last
     * @see String name
     * @see Object
     * @since now
     * @since later
     * @author Me
     * @author You
     * @apiNote Test
     * @apiNote Hidden
     */
    public void showRepeated(int value) {}
    /** @deprecated
     * @author
     * @since
     * @version
     * @return
     * @apiNote
     * @param x
     * @custom
     */
    public void showEmpty(int x) {}
    /** Plain <pre>code
     * @Override
     * public void x() {}
     * </pre>
     * @since 1
     */
    public void showPre() {}
    /** Plain <pre>{@code
     * @Override
     * public void x() {}
     * }</pre>
     * @since 1
     */
    public void showCode() {}
    /** {@return automatically} more.
     * @since 2
     */
    public void showReturn() {}
    /** {@return automatically} more.
     * @return B
     */
    public void showReturnPlus() {}
    /** Text. {@return late} also {@summary two words.} */
    public void showLate() {}
    /** Start <b>bold </b> <i>italic </i> end. */
    public void showInline() {}
    /** A<b> Bold </b> B <em> Nice</em> after. */
    public void showInlineNoGap() {}
    /** Start<p>abc</p> <ul><li> a</li></ul> <p>Next</p>
     * @return <p>paragraph</p>One<br>Two
     */
    public void showLines() {}
    /** {@index "the word" a description} {@index word a description} {@summary here {@code X} ok}. */
    public void showIndex() {}
    /** {@literal A   text }   more {@code A} {@code B} <code> A </code> <code> B </code> . */
    public void showLiteral() {}
    /** text <pre> xx {@code a < b} yy </pre> tail */
    public void showMixed() {}
    /** AAA<pre><code>left &lt; right</code></pre> and {@code after} end */
    public void showPreMixed() {}
    /** inline <a href="https://example.test">ABC</a> <a href="two">DEF</a> and <b>bold</b>. */
    public void showAnchors() {}
    /** Some &AMP; &amp &nbsp;A&nbsp; &LT; &#39; &apos; &xx; &copy text. */
    public void showEntities() {}
    /** words <ul><li><b>Bold</b> two<li>new</ul> then <ol><li>more</ol>. */
    public void showList() {}
    /** <p>intro</p><h2>Heading</h2><p>A</p><hr/>tail */
    public void showHeading() {}
    /** a <dl><dt>term</dt><dd>def</dd><dt>other</dt><dd>d</dd></dl>end */
    public void showDl() {}
}
