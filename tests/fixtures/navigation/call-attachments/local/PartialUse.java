package consumer;
import types.Partial;
import static types.Checks.*;
public class PartialUse {
    public void testexpect(Partial p) { expect(p).equalTo(null); }
    public void testuser(Partial p) { user(p).equalTo(null); }
    public void testsdk(Partial p) { sdk(p).equalTo(null); }
    public void testfails(Partial p) { fails(p).equalTo(null); }
}
