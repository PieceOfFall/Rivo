package check;
import java.lang.annotation.*;
import java.util.List;
@Documented @Target({ElementType.TYPE_USE,ElementType.TYPE_PARAMETER})
@interface Mark {}
@Documented @Target(ElementType.TYPE_USE)
@interface Hint { int value() default 0; }
@Documented @Target(ElementType.METHOD)
@interface Control {}
@Documented @Target({ElementType.METHOD,ElementType.TYPE_USE})
@interface Both {}
@Documented @Target(ElementType.TYPE_PARAMETER)
@interface Item {}
@Target(ElementType.TYPE_USE)
@interface Hidden {}
/** An owner.
 * @since 1
 * @param <V> The value.
 * @param <K> The key of {@code table}.
 * @author AA
 * @see List
 */
class Typed<@Item K extends @Hint Object, @Mark V extends @Mark Number & Comparable<@Mark V>> { // probe
   public @Hint V single(@Mark K key) { return null; } // probe
   public @Both V twice(@Item K key) { return null; } // probe
   public @Control @Mark V mixing(@Mark K key) { return null; } // probe
   public List<@Mark V> nested(List<? extends @Mark V> in) {return null;} // probe
   public <@Item S extends @Hint(3) Number, R extends String> S expanded(R rule) { return null; } // probe
}
class Some<T, V extends @Hidden Number> extends Typed<String,V> { // probe
}
class Naked<T, E extends Number> extends Some<String,E> { // probe
}
/** Child.
 * @param <L> Local.
 */
class Local<L, R extends Number> extends Typed<L,R> { // probe
}
class Direct<Z extends Number> extends Typed<Z,String> { // probe
}
/** Document.
 * @param <A> Parent.
 * @param <B> Next.
 */
interface Bracket<A,B> { // probe
}
class Combine<T,U extends Number> extends Typed<String,U> implements Bracket<T,U> { // probe
}
class Nested<@Mark X> { // probe
    void only(X x) {} // probe
}
class Val<@Item E extends @Hint(7) Object> { // probe
    @Hint(2) public String read() {return null;} // probe
}
class Simple<E extends java.lang.Object> { // probe
   public abstract @Mark String impossible(); // probe
}
abstract class Many<I extends List<@Mark String>> { // probe
   public abstract @Mark String @Hint [] arr(String @Mark [] arr); // probe
}
abstract class Clean {
   public abstract @Hint String result(); // probe
   public abstract @Control @Mark String declared(); // probe
   public abstract @Both String dual(); // probe
   public abstract <X> @Mark X generic(@Mark X input); // probe
   public abstract @Mark String @Hint [] array(@Mark String @Hint [] input); // probe
}
