package lineage;

import java.util.function.Function;
import java.util.function.Supplier;

class KeyCursor {
    KeyCursor() { init(); }
    KeyCursor(String label) { this(); }
    private void init() {}
}
class IdleCursor extends KeyCursor {}
class GuidedCursor extends KeyCursor {
    GuidedCursor(int count) {}
    GuidedCursor(boolean state) { super(); }
    GuidedCursor(String label) { super(label); }
    GuidedCursor() { this(2); }
}
class TokenBatch {
    TokenBatch(String... values) { prepare(); }
    void prepare() {}
}
class NoTokens extends TokenBatch {}
class SomeTokens extends TokenBatch {
    SomeTokens(int count) {}
    SomeTokens(String value) { super(value); }
}
enum GraphMode {
    AUTO, BY_ID(1), FALLBACK(2) { @Override void apply() {} };
    GraphMode() {}
    GraphMode(int value) {}
    void apply() {}
}
class Builders {
    KeyCursor active = new KeyCursor("x");
    void normally() { new KeyCursor(); new KeyCursor(); new KeyCursor("a"); }
    void anonymous() { new KeyCursor() {}; new KeyCursor("a") {}; }
    void references() {
        Supplier<KeyCursor> a = KeyCursor::new;
        Function<String, KeyCursor> b = KeyCursor::new;
        Supplier<TokenBatch> c = TokenBatch::new;
    }
    void lambda() { Supplier<KeyCursor> factory = () -> new KeyCursor(); }
    void batches() { new TokenBatch(); new TokenBatch("yes", "no"); }
}
interface Wire<K> {
    K roundTrip(K value);
}
class WireA implements Wire<String> {
    @Override public String roundTrip(String value) { return value; }
}
class WireB implements Wire<String> {
    @Override public String roundTrip(String value) { return value; }
}
class WireSub extends WireA {
    @Override public String roundTrip(String value) { return super.roundTrip(value); }
}
class WireUsers {
    void asWire(Wire<String> wire) { wire.roundTrip("base"); }
    void asA(WireA wire) { wire.roundTrip("a"); }
    void asB(WireB wire) { wire.roundTrip("b"); }
    void asSub(WireSub wire) { wire.roundTrip("sub"); }
    <T extends WireA> void asBound(T wire) { wire.roundTrip("generic"); }
    void viaRef(WireA wire) { Function<String, String> ref = wire::roundTrip; }
    void useLambda() { Wire<String> fn = text -> text; fn.roundTrip("lambda"); }
    /** @see WireA#roundTrip(String) */
    void docOnly() {}
}
