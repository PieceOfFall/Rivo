package foreign;
public abstract class Frame implements Metric<String> {
    public abstract int measure();
    protected abstract void finish();
    protected void reset() { }
    public void close() { reset(); finish(); }
    public int sample() { return measure(); }
    public void insert() { put("v"); }
    public final void check() { close(); }
}
