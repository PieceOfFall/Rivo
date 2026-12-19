package check;
interface HasErrors {
    /** Load.
     * @param key name
     * @return computed
     * @throws java.io.IOException bad I/O
     * @throws IllegalArgumentException bad key
     */
    int load(String key) throws java.io.IOException;
}
class PlainErrors implements HasErrors {
    public int load(String id) { return 1; } // probe
}
class SomeErrors implements HasErrors {
    public int load(String id) throws java.io.IOException { return 1; } // probe
}
class SubErrors implements HasErrors {
    public int load(String id) throws java.io.FileNotFoundException { return 1; } // probe
}
class ExplicitErrors implements HasErrors {
    /** @throws java.io.IOException see {@inheritDoc}
     * @throws IllegalArgumentException {@inheritDoc}.
     */
    public int load(String id) throws java.io.IOException { return 1; } // probe
}
