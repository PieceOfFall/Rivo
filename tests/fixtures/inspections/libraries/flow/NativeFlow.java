package flow;
public class NativeFlow<T> {
    public static native <U> NativeFlow<U> of(U x);
    public native NativeFlow<T> isNotNull();
    public native NativeFlow<T> check();
    public native T get();
    public native boolean exists();
    public NativeFlow<T> self(){return this;}
    public NativeFlow<T> touch(){count++;return this;}
    int count;
}
