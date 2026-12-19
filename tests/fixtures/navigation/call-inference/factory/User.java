package check;
import check.Factory.*;
import static check.Factory.tops;
public class User {
    void explicit(Child c){Factory.<Child>make().write(c).read().child().base();}
    void unbound(Child c){Factory.make().write(c).read().toString();}
    void limited(Child c){Factory.limited().write(c).read().base();}
    void bounded(Child c){Factory.<Child>limited().write(c).read().child();}
    void cast(Object o){Factory.<Child>convert(o).child();}
    void direct(){Factory.<Child>tops().child();}
    void upper(){Factory.tops().base();}
    void stat(){tops().base();}
    void inferred(Child c){Factory.copy(c).child();}
    void narrowed(Child c){Factory.<Parent>copy(c).base();}
    void lower(Holder<? super Child> h,Child c){h.write(c).read().toString();}
    void lowerParent(Holder<? super Parent> h, Child c){h.write(c);}
    void upperNull(Holder<? extends Parent> h){h.write(null).read().base();}
    void upperGet(Holder<? extends Child> h){h.read().child();}
    void wildcard(Holder<?> h){h.write(null).read().toString();}
    void nested(){Factory.<Child>nested().read().read().child();}
    void array(){Factory.<Child>array()[0].child();}
    void inferArray(){Factory.array()[0].base();}
    void shadow(Duplicate<Other> d){d.<Child>change().read().child();d.unchanged().read().other();}
    void shadowInfer(Holder<Other> h,Child c){h.pass(c).child(); h.<Child>pass(c).child();}
    void inherited(Holder<Child> h){Factory.with(h).read().child();}
    void explicitOverload(Other o){Factory.<Object>make(o).read().toString();}
    void intersection(){Factory.multi().base();Factory.multi().needs();}
    void fixed(){Factory.<Combined>multi().needs();}
    void dependent(Child c){Factory.both(c).read().child();}
    void repeated(){Factory.<Child>make().read().child();Factory.<Other>make().read().other();}
}
