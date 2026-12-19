package api;

import java.util.List;
import java.util.Map;
import hidden.Detail;

public class Surface {
    public Hidden published;
    private Hidden privateOnly;
    public Surface(Hidden h){}
    public Hidden method(Hidden h) throws Failure {return h;}
    protected Hidden[] protectedArray(){return null;}
    public List<Hidden> list(List<? super Hidden> in){return null;}
    public Map<Hidden, List<Hidden[]>> nesting(Hidden... others){return null;}
    public <T extends Hidden> T bound(T arg){return arg;}
    public <Hidden> Hidden shadowed(Hidden arg){return arg;}
    public Detail external(Detail other){return other;}
    public hidden.Detail qualified;
    public hidden.Detail.Inner indexed;
    public PublicChild nested;
    public PrivateChild secret;
    public ProtectedChild protectedClass;
    protected ProtectedChild sameClass;
    public Host.Nested indirect;
    @SuppressWarnings("ClassEscapesDefinedScope")
    public Hidden suppressed;
    public static class PublicChild { public PrivateChild api; }
    private static class PrivateChild { public Hidden inner; }
    protected static class ProtectedChild { public Hidden inner; }
    static class PackageChild { public PrivateChild inner; }
    void local(){ class Local { public PrivateChild inner; } }
}
class Hidden {}
class Failure extends Exception {}
class Host { public static class Nested {} }
