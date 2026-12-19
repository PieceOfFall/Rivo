package tester;
import org.junit.jupiter.api.Test;
public class J5 {
    @Test public void runJ5() {}
    @Test private void privateJ5() {}
    @Test public void parameterJ5(int unused) {}
    @Test void internalJ5() {}
    @Test public static void staticJ5() {}
    public void normalJ5() {}
}
class HiddenJ5 {
    @Test void otherJ5() {}
    @Test public void presentJ5() {}
    @Test public void parameterHiddenJ5(int data) {}
    public void helperJ5() {}
}
