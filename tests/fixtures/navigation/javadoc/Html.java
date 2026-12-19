package check;
public class Html {
    /** one   two <b> and  B </b> <em> abc </em>  now */
    public void showSpaces() {}
    /** Before<br>after<br/><br />last */
    public void showBreaks() {}
    /** before <p class="p">a<p>b</p> c <div>paragraph</div> after */
    public void showParagraph() {}
    /** <b>Bold</b>,<i>em</i> and  <strong>strong</strong>, <s>S</s>, <strike>strike</strike>, <tt>T</tt>, <del>D</del>. */
    public void showEmphasis() {}
    /** A <code> x  y </code> B {@code  a {x}  c  } Z {@literal &lt;} */
    public void showLiteral() {}
    /** This {@code a  +  b} test {@code &lt;li&gt;} and {@literal &lt;x&gt; <code>}. */
    public void showEscaped() {}
    /** A<pre class="file">  a  b
c</pre> . */
    public void showPreAttr() {}
    /** X<pre>   a    &lt;   b
   c
</pre>   + 1 */
    public void showPreRun() {}
    /** A <pre><code>int x = 1;  // hi</code></pre> Z */
    public void showCodePre() {}
    /** Before<pre>
     * {@code
     *   int x;
     *   int y;
     * }
     * </pre>after */
    public void showIndented() {}
    /** Before. <pre>
     * if (a < b && x > y) foo();
     * </pre>
     * @return code
     */
    public void showNaked() {}
    /** <ul><li>a <ul><li>a1<li>a2</ul><li>b</ul> last */
    public void showNested() {}
    /** <ol start="4"><li><p>A</p>Ends<li> B <br> C</li></ol> */
    public void showItems() {}
    /** Math: a < b & c > d, List&lt;X&gt; and &amp;lt; &#65; &#x41; &#x1F600; &copy; &quot; &apos; &hellip; &ndash;. */
    public void showEntities() {}
    /** A <a href='https://example.test/a?x=1&amp;b=2' target='_blank'>simple <b>link</b></a> and <a name="id">title</a>. */
    public void showHref() {}
    /** Text <h3>Details</h3> after <blockquote>first<br>second</blockquote> end. */
    public void showBlocks() {}
    /** Text <img alt='icon' src="some.png">, <kbd>x</kbd>, <span class="X">A</span>, <unknown>foo</unknown>. */
    public void showImage() {}
    /** Table<table><tr><th>1</th><th>2</th></tr><tr><td>a</td><td>b</td></tr></table>final. */
    public void showTable() {}
    /** Hello{@foo abc}after {@systemProperty line.separator} {@index word} {@summary important} late. */
    public void showUnknown() {}
    /** Example. Test {@snippet :
     *    String what = "hello";
     *    System.out.println(what);
     * } end. */
    public void showSnippet() {}
    /** List.
     * @param input description <ol><li>X</li><li>Y</li></ol>
     * @throws IllegalArgumentException bad <ul><li>bad</li></ul>
     * @since <ul><li>one</li></ul>
     */
    public void showTags(String input) {}
}
