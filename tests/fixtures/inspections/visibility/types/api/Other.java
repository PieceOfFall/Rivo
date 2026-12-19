package api;
import static api.Container.Sub;
import api.other.*;
public class Other extends Parent {
    public Member inherited;
    public Other.Member inheritedFull;
    public Sub imported;
    public api.other.Exposed fromOther;
    public Exposed shortName;
    public api.other.Exposed.Nested nested;
    public <D extends java.util.Map<Item, Item>> void takes(D[] array){}
    public void takes(java.util.List<? super Item> array,Item[]... data){}
}
class Container {public static class Sub {}}
