package check;
class Bare {
    public boolean equals(Object other){return false;}
    public int hashCode(){return 0;}
    public String toString(){return null;}
}
class Overload {
    public boolean equals(String other){return false;}
    public int hashCode(int seed){return 0;}
    public String toString(String format){return null;}
}
class Child extends Bare {
    public boolean equals(Object x){return false;}
}
interface ReDeclare {
    boolean equals(Object x);
    int hashCode();
}
class ViaInterface implements ReDeclare {
    public boolean equals(Object x){return false;}
    public int hashCode(){return 0;}
}
