package check;
import java.util.function.Function;
import java.util.concurrent.Executor;

interface Handle<T> {}
class Alternative<T> { public void stop() {} }
class Other extends Common {}
class Common { public void complete() {} }
class Left extends Common {}
class NoMember {}

public abstract class ChainRecovery<T> implements Handle<T> {
    static <V> ChainRecovery<V> from(Handle<V> value) { return null; }
    static <V> ChainRecovery<V> from(ChainRecovery<V> value) { return null; }
    static <V> ChainRecovery<V> single(Handle<V> value) { return null; }
    static <V> ChainRecovery<V> same(String value) { return null; }
    static <V> ChainRecovery<V> same(Integer value) { return null; }
    static <V> ChainRecovery<V> different(String value) { return null; }
    static <V> Alternative<V> different(Integer value) { return null; }
    static Left shared(String value) { return null; }
    static Other shared(Integer value) { return null; }
    public abstract <U> ChainRecovery<U> map(Function<? super T, ? extends U> fn, Executor worker);
    public abstract void finish();

    /** Example.
     * {@snippet :
     *     ChainRecovery.missing(db.user()).map(User::getId, direct())
     *         .map(ActivityService::isLoggedIn, worker).finish();
     * }
     */
    public abstract void showMissing();
    /** Example.
     * {@snippet :
     *     ChainRecovery.from(db.user()).map(User::getId, direct())
     *         .map(ActivityService::isLoggedIn, worker).finish();
     * }
     */
    public abstract void showFrom();
    /** Example.
     * {@snippet :
     *     ChainRecovery.same(db.user()).map(User::getId, direct())
     *         .map(ActivityService::isLoggedIn, worker).finish();
     * }
     */
    public abstract void showSame();
    /** Example.
     * {@snippet :
     *     ChainRecovery.different(db.user()).map(User::getId, direct())
     *         .map(ActivityService::isLoggedIn, worker).finish();
     * }
     */
    public abstract void showDifferent();
    /** Example.
     * {@snippet :
     *     ChainRecovery.single("wrong type").map(User::getId, direct()).finish();
     * }
     */
    public abstract void showSingle();
    /** Example.
     * {@snippet :
     *     ChainRecovery.shared(db.user()).complete();
     * }
     */
    public abstract void showShared();
    /** Example.
     * {@snippet :
     *     ChainRecovery.same(null).finish();
     * }
     */
    public abstract void showNull();
    /** Example.
     * {@snippet :
     *     ChainRecovery.from(null).finish();
     * }
     */
    public abstract void showSpecific();
    /** Example.
     * {@snippet :
     *     ChainRecovery.same().finish();
     * }
     */
    public abstract void showWrongArity();
    /** Example.
     * {@snippet :
     *     ChainRecovery.from(unknown).finish();
     * }
     */
    public abstract void showUnknown();
}
