package tester;
import org.junit.Test;
public class J4 {
    @Test public void runJ4() {}
    @Test private void privateJ4() {}
    @Test public void parameterJ4(int unused) {}
    @Test void internalJ4() {}
    @Test public static void staticJ4() {}
    public void normalJ4() {}
}
class HiddenJ4 {
    @Test void otherJ4() {}
    @Test public void presentJ4() {}
    @Test public void parameterHiddenJ4(int data) {}
    public void helperJ4() {}
}
