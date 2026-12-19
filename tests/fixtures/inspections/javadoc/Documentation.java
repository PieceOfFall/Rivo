package tester;
/**
 * {@snippet :
 *   int x = 3;
 * }
 * {@link java.lang.String}
 * {@code {@snippet : int y; \u007d}
 * @apiNote made
 * @implSpec yes
 * @implNote true
 * @hidden
 * @since 1
 */
public class Documentation {
    /** Inline {@snippet file="Foo.java"} end. */
    public void example() {}
    /** Valid {@systemProperty property.name} and {@index value} inline. */
    public void newer() {}
    /** {@summary Body here} */
    public void summary() {}
    /** {@return a result} */
    public int inline() {return 1;}
    /** Invalid {@snippet} and {@snippets} */
    public void invalid() {}
    /** @snippet some */
    public void block() {}
    /** @return text */
    public void voidResult() {}
    /** {@code hello} */
    public void valid() {}
    /** {@snippet : int x = 3; } */
    @SuppressWarnings("JavadocDeclaration") public void suppress() {}
}
