package consumer;
import types.Origin;
import types.Plain;
import types.Specific;
import static types.Checks.*;

public class App {
    private Origin origin;
    public void defaulted() { expect(origin.load()).equalTo(null); }
    public void direct(Plain p) { expect(p).equalTo(null); }
    public void specific() { expect(origin.special()).equalTo(null); }
    public void specificDirect(Specific p) { expect(p).equalTo(null); }
    public void userDefault(Plain p) { user(p).equalTo(null); }
    public void userBound(Specific p) { user(p).equalTo(null); }
    public void sdkDefault(Plain p) { sdk(p).equalTo(null); }
    public void sdkBound(String text) { sdk(text).equalTo(null); }
    public void failDefault(Plain p) { fails(p).equalTo(null); }
    public void failBound(RuntimeException p) { fails(p).equalTo(null); }
}
