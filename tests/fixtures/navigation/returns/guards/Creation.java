package tester;
import java.util.*;
import java.util.concurrent.*;
public final class Creation {
    private int change;
    private static int count;
    interface Own { void act(); }
    static class Plain { }
    static class Literal { int x = 123; }
    static class Complex { Object a = new Object(); }
    static class Initial { {count++;} }
    static class HasConstructor { HasConstructor(){count++;} }
    static class HasMethod { void call() { count++; } }
    static class Immutable { final String a = "hello"; }
    static class Static { static int x = ++count; }
    public Object testInterface() { return new Own(){ public void act(){change++;} }; }
    public Object testPlain() { return new Plain(); }
    public Object testPlainAnon() { return new Plain(){}; }
    public Object testLiteral() { return new Literal(); }
    public Object testComplex() { return new Complex(); }
    public Object testInitial() { return new Initial(); }
    public Object testHasConstructor() { return new HasConstructor(); }
    public Object testHasMethod() { return new HasMethod(); }
    public Object testImmutable() { return new Immutable(); }
    public Object testStatic() { return new Static(); }
    public Object testThread() {return new Thread(){};}
    public Object testTimer() {return new TimerTask(){ public void run(){ count++; } };}
    public Object testObject() {return new Object(){ {change++;} };}
    public Object testEmptyBlock() {return new Object(){ {} };}
    public Object testAssignment() {return new Runnable(){ {change++;} public void run(){} };}
    public Object testAnonStatic() {return new Runnable(){ {count++;} public void run(){} };}
    public Object testAnonField() {return new Runnable(){ int x = count++;public void run(){} };}
    public Object testAnonCall() {return new Object(){ {System.identityHashCode(this);} };}
    public Object testComparator() {return new Comparator<Integer>(){ public int compare(Integer a, Integer b){return Integer.compare(a,b);} };}
    public Object testUnresolved() {return new Missing(){};}
    public Object testStaticNew() { return new Exception(); }
    public Object testStaticData() { return new java.util.HashMap<>(); }
    public Object testFreshLock() { return new CountDownLatch(0); }
    public Object testNewTimer() { return new Timer(true); }
    public Object testLambda() { return (Runnable)()->change++; }
}
