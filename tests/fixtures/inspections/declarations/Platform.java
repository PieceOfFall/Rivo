package tester;
import java.util.ArrayList;
final class Platform extends ArrayList<String> {
    protected void removeRange(int start,int end) {super.removeRange(start,end);}
    protected void removeRange(int x) {}
    protected Object clone(int x) {return null;}
}
final class Empty {
    protected Object clone() throws CloneNotSupportedException {return super.clone();}
    protected Object clone(Object x) {return x;}
}
final class Stack extends java.util.Stack<String> {
    protected void removeRange(int start,int end) {super.removeRange(start,end);}
    protected void removeRange(long start,int end) {}
}
final class Custom extends java.util.LinkedHashMap<String, Integer> {
    protected boolean removeEldestEntry(java.util.Map.Entry<String,Integer> e) {return false;}
    protected boolean removeEldestEntry(String e) {return false;}
}
