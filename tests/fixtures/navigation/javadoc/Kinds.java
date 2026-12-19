package check;
import java.util.List;
import java.lang.annotation.Documented;
@Documented @interface Flag { // probe Flag
    String text() default "example"; // probe text
    int count(); // probe count
}
enum Level implements Runnable { // probe Level
    START, END;
    public void run() {}
}
record RecordPair<X>(X first, String second) implements Runnable { // probe RecordPair
    public void run() {}
}
/** A type.
 * @param id key
 * @param text description
 */
record Label(int id, String text) {} // probe Label
sealed class Parent permits Alpha, Beta {} // probe Parent
final class Alpha extends Parent {} // probe Alpha
non-sealed class Beta extends Parent {} // probe Beta
sealed interface Numbers {} // probe Numbers
record Empty() implements Numbers {} // probe Empty
class Owner {
    static final class Shape {} // probe Shape
    transient volatile Object data; // probe data
    private synchronized final <T> T value(T what) { return what; } // probe value
    public native synchronized void call(); // probe call()
}
