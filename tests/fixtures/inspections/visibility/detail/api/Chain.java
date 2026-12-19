package api;
public interface Chain extends HiddenBase<Failure> {
    interface Level {}
    Level get();
    Local nested();
    class Local {}
    Choice value(Choice... in);
}
interface HiddenBase<T>{}
