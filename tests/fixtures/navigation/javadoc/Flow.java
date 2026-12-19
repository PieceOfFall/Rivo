package check;
class Flow {
    /** A
     * @return <p>text</p>after.
     * @since X
     */
    public void one() {} // probe
    /** A
     * @return before <p>text</p>after.
     */
    public void two() {} // probe
    /** A
     * @return any<br>thing
     */
    public void three() {} // probe
    /** A
     * @return <ul><li>one</ul>after.
     */
    public void four() {} // probe
    /** A
     * @return <div>inside</div>after
     */
    public void five() {} // probe
    /** <pre>{@code int i = 42;}</pre>
     * @param value <p>Here</p>OK
     * @return <p> text<br/>more
     * @since Text <p>Line 2
     */
    public void six(int value) {} // probe
    /** A
     * @return plain
     * @throws Exception text
     * @since X
     */
    public void seven() {} // probe
}
