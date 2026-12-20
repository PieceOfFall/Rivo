package consumer;
import types.Plain;
import static types.Checks.*;
public class More {
    public void stringexpect(String p) { expect(p).equalTo(null); }
    public void stringuser(String p) { user(p).equalTo(null); }
    public void exceptionexpect(RuntimeException p) { expect(p).equalTo(null); }
    public void exceptionuser(RuntimeException p) { user(p).equalTo(null); }
    public void plainexpect(Plain p) { expect(p).equalTo(null); }
    public void plainuser(Plain p) { user(p).equalTo(null); }
    public void numberexpect(Integer p) { expect(p).equalTo(null); }
    public void numberuser(Integer p) { user(p).equalTo(null); }
    public void boolexpect(boolean p) { expect(p).equalTo(null); }
    public void booluser(boolean p) { user(p).equalTo(null); }
    public void objectexpect(Object p) { expect(p).equalTo(null); }
    public void objectuser(Object p) { user(p).equalTo(null); }
}
