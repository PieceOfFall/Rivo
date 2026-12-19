package check;
interface Alpha {
    /** Alpha.
     * @param aa alpha name
     * @return alpha result
     */
    int run(String aa);
}
interface Zulu {
    /** Zulu.
     * @param zz zulu name
     * @return zulu result
     */
    int run(String zz);
}
interface Top {
    /** Top.
     * @param up top name
     * @return top result
     */
    int run(String up);
}
interface TopAgain extends Top {
    /** Again.
     * @return again result
     */
    int run(String value); // probe
}
interface TopEmpty extends Top {
    int run(String other); // probe
}
interface Follows extends Top {}
interface Further extends TopEmpty {}
interface Mixed extends Zulu, Alpha {
    int run(String thing); // probe
}
interface Inherits extends Top {
    /** Derives {@inheritDoc}
     * @param middle middle ({@inheritDoc})
     * @return {@inheritDoc} plus
     */
    int run(String middle); // probe
}
abstract class Grand {
    /** Grand.
     * @param code grand name
     * @return grand result
     */
    public abstract int run(String code);
}
abstract class Parent extends Grand {
    /** Parent.
     * @param p parent name
     * @return parent result
     */
    public int run(String p) { return 1; } // probe
}
abstract class Partial extends Grand {
    public int run(String p) { return 2; } // probe
}
class Child extends Parent {
    public int run(String token) {return 7;} // probe
}
class ChildPartial extends Partial {
    public int run(String token) {return 3;} // probe
}
class ChildWithBoth extends Parent implements Zulu, Alpha {
    public int run(String token) {return 9;} // probe
}
class Ahead extends Grand implements Zulu, TopAgain {
    public int run(String token) {return 9;} // probe
}
class InheritedInterfaces implements Zulu, Alpha {
    public int run(String token) {return 0;} // probe
}
class Reversed implements Alpha, Zulu {
    public int run(String token) {return 0;} // probe
}
class Copies implements TopAgain {
    public int run(String token) {return 0;} // probe
}
class Duplicate implements TopAgain,Top {
    public int run(String token) {return 0;} // probe
}
class CommonRoot implements TopAgain,TopEmpty {
    public int run(String token) {return 0;} // probe
}
class Unchanged implements Follows {
    public int run(String token) {return 0;} // probe
}
class SkipEmpty implements TopEmpty, Alpha {
    public int run(String token) {return 0;} // probe
}
class SkipIndirect implements Follows, Alpha {
    public int run(String token) {return 0;} // probe
}
class DeepSkip implements Further, Alpha {
    public int run(String token) {return 0;} // probe
}
class Embedded implements Inherits {
    public int run(String token) {return 0;} // probe
}
class InlineChild implements Inherits {
    /** Extra: {@inheritDoc}
     * @param token includes {@inheritDoc}
     * @return now {@inheritDoc}
     */
    public int run(String token) {return 0;} // probe
}
class Declares implements Top {
    /** Local only. */
    public int run(String name) {return 0;} // probe
}
interface Defaulted extends Top {
    /** Default body. */
    default int run(String key) { return 3; } // probe
}
interface Redeclared extends Defaulted {
    int run(String key); // probe
}
class UsesDefault implements Defaulted {
    public int run(String name) {return 8;} // probe
}
class FromParent extends Parent implements TopAgain {
    /** local {@inheritDoc} */
    public int run(String name) {return 8;} // probe
}
class Plain implements Top {
    /** @param x new x */
    public int run(String x) { return 1; } // probe
}
interface Over {
    /** No params */
    int other();
    /** Wrong. */
    int run(long arg);
    /** Correct. */
    int run(String arg);
}
abstract class OverImpl implements Over {
    public int run(String x) {return 0;} // probe
}
abstract class Printable {
    /** A line. */
    public String toString() {return "";} // probe
}
class Printed extends Printable {
    public String toString() {return super.toString();} // probe
}
