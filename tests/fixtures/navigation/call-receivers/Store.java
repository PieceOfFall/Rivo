package check;
import java.util.Map;
import java.util.AbstractMap;
import java.util.AbstractMap.SimpleImmutableEntry;
import java.util.AbstractMap.SimpleEntry;
abstract class Base<K,V> extends AbstractMap<K,V> {}
abstract class Store<K,V> extends Base<K,V> {
    static final class Pair<X,Y> extends SimpleImmutableEntry<X,Y> {
        Pair(X left,Y right){super(left,right);}
    }
    static final class Node<K,V> extends SimpleEntry<K,V> {
        Node(K k,V v){super(k,v);}
    }
    abstract Pair<K,V> pick(Object x);
    private void erase(Pair<K,V> p){}
    public V remove(Object k){
        Pair<K,V> p=pick(k);
        if(p==null)return null;
        else {erase(p);return p.getValue();}
    }
    V read(Pair<K,V> p){return p.getValue();}
    V readNode(Node<K,V> p){return p.getValue();}
    V fromMap(Map.Entry<K,V> p){return p.getValue();}
    V direct(SimpleImmutableEntry<K,V> p){return p.getValue();}
    V fromCall(Object x){return pick(x).getValue();}
    V fromLocal(Object x){Pair<K,V> p=pick(x);return p.getValue();}
    int asHash(Pair<K,V> p){return p.hashCode();}
    V inline(K k,V v){return new Pair<K,V>(k,v).getValue();}
}
class Item<K,V> extends AbstractMap.SimpleImmutableEntry<K,V> {
    Item(K k, V v) {super(k,v);}
    V base(){return super.getValue();}
    V local(){return getValue();}
}
class Client {
    String typed(Store.Pair<Integer,String> p){return p.getValue();}
    String qualified(Item<Integer,String> p){return p.getValue();}
    String nested(java.util.AbstractMap.SimpleImmutableEntry<Integer,String> p){return p.getValue();}
    String simple(AbstractMap.SimpleImmutableEntry<Integer,String> p){return p.getValue();}
    String entry(Map.Entry<Integer,String> p){return p.getValue();}
}
