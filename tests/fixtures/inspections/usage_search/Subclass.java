package tester;
public class Subclass extends Parent {
    @Override public void normal() {}
    @Override public void inherited(String text) {System.out.print(text);}
}
