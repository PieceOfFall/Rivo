package tester;
public class Site {
    /** {@link Members#plain()} {@linkplain Members#named label} {@code Members#code()}
     * {@value Members#ONE} {@link Members#TWO} {@link Members#shadow}
     * {@link Members#overload} {@link Members#typed(long)} {@link Members#bad(String)}
     * {@link Members#variadic(int[])} {@literal {@link Members#escaped()}}
     * Members#plainWord()
     * @see Members#see()
     * @see Members#label another label
     */
    public void showLinks() {}
    // {@link Members#comment()}
    public void block() {
        /** {@link Members#inline()} */
        System.out.println();
    }
    /** {@link Members#dangling()} */
}
