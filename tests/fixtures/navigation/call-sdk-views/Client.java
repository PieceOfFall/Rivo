package local;
import sample.Family;
abstract class Fixed extends Family.Common<String> {
    public int amount(){return 0;}
}
abstract class Open<X> extends Family.Common<X> {
    public int amount(){return 1;}
}
abstract class Via<X> implements Family.Branch<X> {
    public int amount(){return 2;}
}
abstract class Raw extends Family.Common {
    public int amount(){return 3;}
}
