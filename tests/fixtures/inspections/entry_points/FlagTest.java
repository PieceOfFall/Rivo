package tester;

@Marker
public class FlagTest {
    public String key;
    public void regular(int value) {}
    @Marker public void method(@Marker int number) {}
    @java.lang.Deprecated public void stale(@Deprecated int oldArg) {}
    @SuppressWarnings("unused") public void skipped(int payload) {}
    public void semicolon(@SuppressWarnings("unused") int unused, @SuppressWarnings("other") int unhandled) {}
    @SafeVarargs public static <T> void list(T... args) {}
    @Override public String toString() {return "";}
}
@Marker class Side {
    @Marker public String member;
    @Marker private void step() {}
}
class Extra {
    @Marker public static void entry() {}
}
class Before {
    @Deprecated public void previous(int count) {}
}
@Deprecated class Was {
    public void current(int now) {}
    public int counter;
}
class NoUse { @Override public void missing(int methodArg) {} }
