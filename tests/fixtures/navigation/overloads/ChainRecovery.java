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


    static <V> V passthrough(V value) {return value;}
    static ChainRecovery<String> cast(Handle<Object> a) {return null;}
    static ChainRecovery<Integer> cast(ChainRecovery<Object> a) {return null;}
    static ChainRecovery<String> retry(Handle<Object> a) {return null;}
    static Alternative<Integer> retry(ChainRecovery<Object> a) {return null;}
    static ChainRecovery<String> filter(String a) {return null;}
    static Alternative<Integer> filter(String a, String b) {return null;}
    static ChainRecovery<String> retry2(String a) {return null;}
    static ChainRecovery<Integer> retry2(Integer a) {return null;}
    static Left[] sharedArr(String a) {return null;}
    static Other[] sharedArr(Integer a) {return null;}
    public void test0() { ChainRecovery.missing(db.user()).finish(); }
    public void test1() { ChainRecovery.from(db.user()).finish(); }
    public void test2() { ChainRecovery.same(db.user()).finish(); }
    public void test3() { ChainRecovery.different(db.user()).finish(); }
    public void test4() { ChainRecovery.single("wrong type").finish(); }
    public void test5() { ChainRecovery.shared(db.user()).complete(); }
    public void test6() { ChainRecovery.same(null).finish(); }
    public void test7() { ChainRecovery.from(null).finish(); }
    public void test8() { ChainRecovery.same().finish(); }
    public void test9() { ChainRecovery.from(unknown).finish(); }
    public void test10() { ChainRecovery.from(bad.value).finish(); }
    public void test11() { ChainRecovery.from(new MissingType()).finish(); }
    public void test12() { ChainRecovery.from(passthrough(unknown)).finish(); }
    public void test13() { ChainRecovery.cast(unknown).finish(); }
    public void test14() { ChainRecovery.cast(db.user()).finish(); }
    public void test15() { ChainRecovery.retry(unknown).finish(); }
    public void test16() { ChainRecovery.retry(db.user()).finish(); }
    public void test17() { ChainRecovery.retry(false).finish(); }
    public void test18() { ChainRecovery.retry(null).finish(); }
    public void test19() { ChainRecovery.filter(false).finish(); }
    public void test20() { ChainRecovery.retry2(false).finish(); }
    public void test21() { ChainRecovery.retry2(null).finish(); }
    public void test22() { ChainRecovery.sharedArr(null)[0].complete(); }
    public void test23() { ChainRecovery.from(unknown()).finish(); }
    public void test24() { ChainRecovery.from((unknown)).finish(); }
    public void test25() { ChainRecovery.from(this.unknown).finish(); }
    public void test26() { ChainRecovery.from((String)unknown).finish(); }
    public void test27() { ChainRecovery.from(1).finish(); }
    public void test28() { ChainRecovery.from("s").finish(); }
}
