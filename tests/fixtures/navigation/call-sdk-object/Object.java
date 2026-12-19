package java.lang;
public class Object {
    public boolean equals(Object x){return this==x;}
    public native int hashCode();
    public String toString(){return null;}
    public final native Class<?> getClass();
}
