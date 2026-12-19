package tester;
/**
 * @param <T> named
 * @serialData hi
 * @serialField x int desc
 * @version abc
 * @throws IllegalArgumentException bad
 * @return present
 * @uses java.lang.String
 * @provides java.lang.String
 * {@literal value}
 */
public class Kinds<T> {
    /**
     * @author foo
     * @version foo
     * @param field hello
     * @throws IllegalStateException bad
     * @return present
     * @serial description
     * @serialData hello
     * @serialField x int desc
     */
    public int field;
    /**
     * @author foo
     * @version foo
     * @return value
     * @serial data
     * @serialData desc
     * @serialField x int desc
     */
    public Kinds() {}
    /**
     * {@code class C {
     *   @return
     *   @param label
     *   @throws java.io.IOException bad
     * } }
     * {@a$bc test}
     * @version abc
     * @author me
     * @return the value
     * @serial data
     * @serialField x int desc
     */
    public int execute() {return 2;}
}
