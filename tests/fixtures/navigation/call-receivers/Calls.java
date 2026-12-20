package view;
import java.util.function.Supplier;
import java.util.function.Function;
class Root { public String describe() {return "";} }
class Target extends Root { @Override public String describe() {return "x";} }
class Sibling extends Root {
    final String whenBuilt = describe();
    String inside() { return describe(); }
    String onThis() { return this.describe(); }
    String onSuper() { return super.describe(); }
    Supplier<String> inLambda() { return this::describe; }
}
class Custom extends Root { @Override public String describe() {return "y";} }
class Other { public String describe() {return "";} }
interface Top { String name(); }
interface Left extends Top {}
interface Right extends Top {}
class Impl implements Left { public String name() {return "";} }
class Calls {
    String normal(Sibling s) {return s.describe();}
    String direct(Target s) {return s.describe();}
    String base(Root s) {return s.describe();}
    Function<Sibling,String> type() {return Sibling::describe;}
    Function<Target,String> subType() {return Target::describe;}
    Function<Root,String> parentType() {return Root::describe;}
    Function<Custom,String> customType() {return Custom::describe;}
    Function<Other,String> alien() {return Other::describe;}
    Supplier<String> bound(Sibling x) {return x::describe;}
    Supplier<String> boundParent(Root x) {return x::describe;}
    Supplier<String> boundSub(Target x) {return x::describe;}
    Supplier<String> shadow(Sibling Target) {return Target::describe;}
    Function<Right,String> typeInterface() {return Right::name;}
    Supplier<String> boundInterface(Right x) {return x::name;}
    String callInterface(Right x) {return x.name();}
    Function<Left,String> leftType() {return Left::name;}
    Supplier<String> leftBound(Left x) {return x::name;}
    String leftCall(Left x) {return x.name();}
}
