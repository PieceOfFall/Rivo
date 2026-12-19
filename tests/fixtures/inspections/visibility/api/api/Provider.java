package api;
public abstract class Provider<T extends Hidden> extends Hidden implements PkgInterface {
    protected interface Inside {}
    public Inside get(){return null;}
    protected Hidden visibleProtected;
    public static class Bound<U extends Hidden>{}
    public void use(Bound<? extends Hidden> value){}
}
interface PkgInterface {}
