package tester;
import hooks.Launch;
@interface Marker {}
@Marker @interface Alias {}
@Alias @interface AliasMore {}
@interface Neutral {}
@Marker class Watched {
    public void child(int x) {}
}
class UsesHook {
    @Marker public void call(int direct) {}
    @Alias public void other(int meta) {}
    @AliasMore private void deeper(int far) {}
    @Neutral public void skip(int neutral) {}
    public void param(@Marker int id, int plain) {}
}
class OnlyAlias {
    @AliasMore public String label;
}
class Pattern {
    @Launch public void hook(int pattern) {}
    public String peer;
}
class ParameterOnly {
    public void read(@Alias int covered) {}
}
class GeneratedShadow {
    @Generated("y") public void plain(int num) {}
}
@interface Generated { String value(); }
