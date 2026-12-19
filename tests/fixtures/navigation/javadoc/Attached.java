package check;
public class Attached {
    /** attaches */ // plain
    public void showComment() {}
    /** attaches */
    // TODO
    @SuppressWarnings("unused")
    public void showAnnotation() {}
    /** attaches */

    // unrelated

    public void showLineGap() {}
    /** attaches */
    /* Note */
    public void showBlock() {}
    /** first */
    /** second */
    public void showTwo() {}
    /* true block
     /*******************
     * NOT a Javadoc
     */
    public void showBanner() {}
    /*****************
     * Heading
     *****************/
    public void showStars() {}
    /**/
    public void showVoid() {}
    /** Text {@code /** comment start} and end. */
    public void showInside() {}
    /** Before annotation */
    @Deprecated
    /** After annotation */
    public void showAfterAnnotation() {}
    public int x; /** end of field? */
    public void showEndOfLine() {}
    /** A list {@code @param}.
     * @author One
     * @param <T> argument
     * @version 1
     * @since 2
     * @see String
     * @deprecated why
     * @foo note
     */
    public void showSections() {}
}
