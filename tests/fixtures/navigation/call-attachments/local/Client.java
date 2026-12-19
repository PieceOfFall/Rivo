package local;
import check.Library;
public class Client {
    void first(){Library.hit(1);}
    void second(){Library.hit("ok");}
    void missing(){Library.missing();}
    void same(Library value){value.same("ok");}
    void raw(Library value){value.raw(null);}
    void inner(){Library.Nested.number();}
    void visit(){Library.compiled();}
    void all(Library value){first();second();missing();same(value);raw(value);inner();visit();}
}