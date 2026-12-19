package check;
import java.util.List;
class ParentValue<T> {
    public void apply(T target) {}
    public <A extends Number> void typed(List<A> values) {}
}
class Real extends ParentValue<Number> {
    @Override public void apply(Number val) {}
    @Override public <B extends Number> void typed(List<B> args) {}
}
class Bad extends ParentValue<Long> {
    @Override public void apply(int m) {}
    @Override public <B extends CharSequence> void typed(List<B> args) {}
}
