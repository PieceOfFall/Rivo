package tester;
import org.testng.annotations.Test;
public class NG {
    @Test public void runNG() {}
    @Test private void privateNG() {}
    @Test public void parameterNG(int unused) {}
    @Test void internalNG() {}
    @Test public static void staticNG() {}
    public void normalNG() {}
}
class HiddenNG {
    @Test void otherNG() {}
    @Test public void presentNG() {}
    @Test public void parameterHiddenNG(int data) {}
    public void helperNG() {}
}
