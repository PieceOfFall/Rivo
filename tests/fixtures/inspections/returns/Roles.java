package tester;
@interface CanIgnoreReturnValue {}
@interface Test {}
@interface Bean {}
@interface GetMapping {}
public class Roles {
    @CanIgnoreReturnValue public int tagCanIgnoreReturnValue() {return 1;}
    public void usetagCanIgnoreReturnValue(int i) { tagCanIgnoreReturnValue(); }
    @Test public int tagTest() {return 1;}
    public void usetagTest(int i) { tagTest(); }
    @Bean public int tagBean() {return 1;}
    public void usetagBean(int i) { tagBean(); }
    @GetMapping public int tagGetMapping() {return 1;}
    public void usetagGetMapping(int i) { tagGetMapping(); }
    @Deprecated public int tagDeprecated() {return 1;}
    public void usetagDeprecated(int i) { tagDeprecated(); }

    /** @deprecated no longer */ public int docDeprecated(){return 1;}
    public void users() {docDeprecated();}
    public int suite(){return 2;}
    public void suites(){suite();}
    public int overridden(){return 3;}
    public void useOverridden(){overridden();}
}
class Child extends Roles {
    public int overridden(){return super.overridden();}
}
