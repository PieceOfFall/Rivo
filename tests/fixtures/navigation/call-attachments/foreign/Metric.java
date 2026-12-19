package foreign;
public interface Metric<T> {
    int measure();
    void put(T value);
    default int twice() { return measure() + measure(); }
}
