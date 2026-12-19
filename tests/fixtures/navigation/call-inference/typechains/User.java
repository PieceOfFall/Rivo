package check;
import java.util.*;
import check.TypeChains.*;
import static check.TypeChains.*;
public class User {
    void direct(Iterable<First> i){one(i).touch();}
    void through(Items<First> items){one(items).touch();}
    void derived(Derived<First> items){one(items).first();}
    void list(List<First> list){one(list).touch();}
    void collection(Collection<Second> items){one(items).touch();}
    void abstractList(Parent<First> p){one(p).touch();}
    void loose(Items<First> items){raw(items).first();}
    void upper(Items<? extends First> items){next(items).first();}
    void wildcard(Items<? extends First> items){one(items).touch();}
    void lower(List<? super First> items){raw(items).toString();}
    void general(Items<All> a){one(a).touch();}
    void map(Attr<First,Second> map){value(map).first();key(map).second();}
    void hash(LinkedHashMap<String,First> map){value(map).first();}
    void opposite(Opposite<Second,First> duo){TypeChains.second(duo).second();}
    void nested(Enclosing<First> box){deep(box).first();}
    void explicit(List<First> list){TypeChains.<All>next(list).touch();}
}
