package check;
import java.util.*;
interface Base { default void probe(){} }
class Parent implements Base {
    public void probe(){}
    void callParent() {probe();}
    void viaParentThis() {this.probe();}
    void delegate() {Base.super.probe();}
}
class Sibling extends Parent {
    void callSibling() {probe();}
    void viaSiblingThis() {this.probe();}
}
class Leaf extends Parent {
    public void probe(){}
    void callLeaf() {probe();}
    void viaLeafThis() {this.probe();}
    void invokeSuper(){super.probe();}
}
class Child extends Leaf {
    void callChild(){probe();}
    void viaChildThis(){this.probe();}
}
class Specific extends Leaf {
    public void probe(){}
    void callSpecific(){probe();}
    void viaSpecificThis(){this.probe();}
    void callSuperLeaf(){super.probe();}
}
class Other extends Parent {
    public void probe(){}
    void callOther(){probe();}
}
class Aaa {
    void base(Base x){x.probe();}
    void parent(Parent x){x.probe();}
    void sibling(Sibling x){x.probe();}
    void child(Child x){x.probe();}
    void leaf(Leaf x){x.probe();}
    void specific(Specific x){x.probe();}
    void other(Other x){x.probe();}
    <T extends Base> void genBase(T x){x.probe();}
    <T extends Parent> void genParent(T x){x.probe();}
    <T extends Sibling> void genSibling(T x){x.probe();}
    <T extends Child> void genChild(T x){x.probe();}
    <T extends Leaf> void genLeaf(T x){x.probe();}
    <T extends Specific> void genSpecific(T x){x.probe();}
    <T extends Other> void genOther(T x){x.probe();}
    void refOther(Other x){Runnable r=x::probe;}
    void refParent(Parent x){Runnable r=x::probe;}
    void refLeaf(Leaf x){Runnable r=x::probe;}
    void refChild(Child x){Runnable r=x::probe;}
    void refSibling(Sibling x){Runnable r=x::probe;}
}
class Subject { public boolean equals(Object other){return this==other;} }
final class Stranger {}
interface Role {}
abstract class Basket extends AbstractSet<String> {public abstract int size();}
class Aab<T> {
    void AaaObject(Object x){x.equals(null);}
    void AaaSubject(Subject x){x.equals(null);}
    void AaaOther(Stranger x){x.equals(null);}
    void AaaBoundless(T x){x.equals(null);}
    void AaaClass(Class<?> x){x.equals(null);}
    void AaaInterface(Role x){x.equals(null);}
    void AaaArray(int[] x){x.equals(null);}
    void AaaMap(Map<String,Object> m){m.get("x").equals(null);}
    void AaaClassMap(Map<String,Class<?>> m){m.get("x").equals(null);}
    void AaaOtherMap(Map<String,Stranger> m){m.get("x").equals(null);}
    void AaaGenericMap(Map<String,T> m){m.get("x").equals(null);}
    void AaaWild(List<?> m){m.get(0).equals(null);}
    void AaaWildBound(List<? extends Stranger> m){m.get(0).equals(null);}
    void AaaLowerBound(List<? super Stranger> m){m.get(0).equals(null);}
    <U extends Role> void AaaGenRole(U x){x.equals(null);}
    <U extends Stranger> void AaaGenOther(U x){x.equals(null);}
    <U extends Subject> void AaaGenSubject(U x){x.equals(null);}
    <U extends Number> void AaaGenNumber(U x){x.equals(null);}
    void AaaCollection(Collection<?> x){x.size();}
    void AaaList(List<?> x){x.size();}
    void AaaSet(Set<?> x){x.size();}
    void AaaSortedSet(SortedSet<?> x){x.size();}
    void AaaTreeSet(TreeSet<?> x){x.size();}
    void AaaAbstractList(AbstractList<?> x){x.size();}
    void AaaAbstractSet(AbstractSet<?> x){x.size();}
    void AaaAbstractCollection(AbstractCollection<?> x){x.size();}
    void AaaHashSet(HashSet<?> x){x.size();}
    <U extends List<Integer>> void AaaGenList(U x){x.size();}
    <U extends SortedSet<Integer>> void AaaGenSortedSet(U x){x.size();}
    <U extends Collection<Integer>> void AaaGenCollection(U x){x.size();}
}