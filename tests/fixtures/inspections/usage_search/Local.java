package tester;
/** {@link #classTag()} {@link #abbreviated} {@link #FLAG} {@link Helper}
 * @see #seen()
 */
public class Local {
    public static final int FLAG = 123;
    /** {@link #self()} */
    public void self() {}
    public void classTag() {}
    public void abbreviated() {}
    public void seen() {}
    public void sibling() {}
    public void siblings(int param) {System.out.print(param);}
    public void siblings() {}
    public void literal() {}
    private void hidden() {}
    /** {@link #sibling()} {@link #siblings} {@code #literal()} {@link #hidden()} */
    public void showLocal() {}
}
class Helper {}
