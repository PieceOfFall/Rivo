package tester;
import static tester.Callee.staticImport;
/** {@link Callee#separateLink()} */
class Caller {
    public void serve() {
        Callee.separateLink(); Callee.localLink(); staticImport(); Callee.literal();
        Callee.overloaded(1); Callee.overloaded(); Callee.actual();
    }
}
