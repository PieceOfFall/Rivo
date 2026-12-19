package tester;
/**
 * A {@snippet : int a = 1; } B {@snippet : int b = 2; }
 * {@code {@snippet : int coded; }}
 * {@literal {@snippet : int literal; }}
 * <pre>{@snippet : int actual; }</pre>
 * <pre><code>{@snippet : int another; }</code></pre>
 *
 * {@snippet :
 *     if (true) {
 *         run();
 *     }
 *
 *     more();
 * }
 * {@docRoot} {@index s} {@inheritDoc} {@systemProperty name} {@custom name}
 * @hidden
 * @weirdTag text
 */
public class Samples {
    /**
     * {@snippet file="Found.java"}
     * {@snippet file=Other.txt}
     * {@snippet file='More.txt'}
     * {@snippet file="subdir/Child.txt"}
     * {@snippet class="demo.Code"}
     * {@snippet class="demo.More"}
     * {@snippet class="String"}
     * {@snippet file="subdir/Missing.java" lang="java"}
     */
    public void external() {}
    /**
     * Text.
     * @param n value {@snippet : int k = 1; }
     * @return {@snippet : String a; }
     * @since {@snippet file="Example.java"}
     */
    public int tests(int n) {return n;}
    /** {@snippet file="Missing.java"} */
    @SuppressWarnings({"JavadocDeclaration","JavadocReference"}) public void hush() {}
    /** {@snippet file="Missing.java"} */
    @SuppressWarnings("JavadocDeclaration") public void noDecl() {}
    /** {@snippet file="Missing.java"} */
    @SuppressWarnings("JavadocReference") public void noRef() {}
    /** { @snippet : int x; } */
    public void space() {}
    /** {@Snippet : int x; } */
    public void upper() {}
    /** {@code abc {@custom hello} } */
    public int field;
    /** {@snippet : int x; } */
    public int another;
    /** @snippet foo */
    public void block() {}
    /** {@snippet : int y; } */
    /** main comment */
    public void stacked() {}
    /** text {@snippet : int x; } */
}
