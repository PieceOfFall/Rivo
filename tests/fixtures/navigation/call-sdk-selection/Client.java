package local;
import sample.Tree;
abstract class Fixed extends Tree.Abstract<String> {
    public int amount(){return 0;}
}
abstract class Other implements Tree.Side<String> {
    public int amount(){return 0;}
}
abstract class Via implements Tree.Dual<String> {
    public int amount(){return 1;}
}
abstract class Open<X> extends Tree.Abstract<X> implements Tree.Mid<X> {
    public int amount(){return 2;}
}

abstract class Back implements Tree.Reverse<String> {
    public int amount(){return 2;}
}
abstract class Through implements Tree.Dual<String>,Tree.Reverse<String> {
    public int amount(){return 2;}
}
