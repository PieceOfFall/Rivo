package check;
import check.Chain.*;
import java.lang.annotation.*;
@Target(ElementType.TYPE_USE) @interface Note {}
public class User {
 void upper(Hold<?> h){h.get().base();}
 void varRead(Hold<?> h){var a=h.get();a.base();}
 void lower(Hold<? super Child> h,Child c){h.put(c).get().base();}
 void narrower(Hold<? extends Child> h){h.get().child();}
 void chain(Bound<Child,?> h){h.get().child();}
 void nullBound(){Chain.id(null).base();}
 void nullChild(){Chain.<Child>id(null).child();}
 void forward(){Chain.cross().base();}
 void pair(){Chain.<Side,Child>both().left().side();Chain.<Side,Child>both().right().child();}
 void overload(){Chain.<Child>test("hello").side();}
 void object(){Chain.<Child>test(new Object()).child();}
 void typed(Child c){Chain.<Parent>test(c).base();}
 void raw(){Chain.<Child>raw().child();}
 void ref(){Producer<Child> p=Chain::<Child>make; p.make().child();}
 void array(Child[] arr){Chain.<Child>first(arr).child();}
 void type(Child c){Chain.<@Note Child>build().put(c).get().child();}
 void varUpper(){var a=Chain.build();a.get().base();}
 void varUnbound(){var a=Chain.both();a.left().toString();}
 void baseOnly(){Chain.make().base();}
 void fixed(Child c){Chain.id(c).child();}
}
