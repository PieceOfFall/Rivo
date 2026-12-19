package check;
import java.util.AbstractList;
import java.util.List;
import java.util.Map;
import java.lang.annotation.*;
@Documented @Target({ElementType.TYPE_USE,ElementType.TYPE_PARAMETER})
@interface Decorated { int value() default 0; }
@Documented @Target(ElementType.TYPE_PARAMETER)
@interface ObjectParameter {}
/** Documentation here.
 * @param <L> Parent class.
 * @param <R> Secondary class.
 */
class Origin<L,R> { }
/** Description.
 * @param <A> Left interface.
 * @param <B> Right interface.
 */
interface Super<A,B> { }
/** Inheriting. */
class Inherited<S,T> extends Origin<String,Long> implements Super<T,S> { } // probe Inherited
/** Mixed.
 * @param <S> Explicit {@inheritDoc}.
 */
class Mixed<S,T> extends Origin<T,S> implements Super<S,T> { } // probe Mixed
class Empty<S,T> extends Origin<S,T> { } // probe Empty
/** There. */
class Further<P,Q> extends Empty<P,Q> { } // probe Further
/** Here. */
class Mapped<P,Q> extends Empty<P,Q> implements Super<Q,P> { } // probe Mapped
/** SDK. */
abstract class MappedList<U> extends AbstractList<U> implements List<U> { } // probe MappedList
/** SDK interface. */
interface Mapping<K,V> extends Map<K,V> { } // probe Mapping
class Annotated<@ObjectParameter T extends @Decorated(7) Object, @Decorated E extends @Decorated(4) Number> { // probe Annotated
    public @Decorated(1) String value() { return null; } // probe value()
    public <@Decorated(3) C extends @Decorated(3) Object> @Decorated(7) C result(@Decorated(5) C v) {return v;} // probe result
    public @Decorated List<@Decorated T> test(@Decorated List<? extends @Decorated T> input) { return null; } // probe test(
}
