package check;
import java.util.List;
public class DocSnips {
    public static void own(int x) {}
    /** Begin {@snippet : int count = 2; count++;} end. */
    public void showInline() {}
    /** Begin {@snippet lang="text" : hello <b>word</b> & x;} end. */
    public void showPlain() {}
    /** Begin {@snippet lang="xx" : System.out.println("hi");} end. */
    public void showUnknown() {}
    /** Begin {@snippet lang="JavaScript" : alert("foo");} end. */
    public void showJs() {}
    /** Begin {@snippet lang="JAVA" : String example = "test";} end. */
    public void showJava() {}
    /** Begin {@snippet : String what = "hello";
     *  System.out.println(what);} end. */
    public void showUse() {}
    /** Begin {@snippet : int x = Math.abs(-1);
     *  int y = Integer.parseInt("123");} end. */
    public void showMath() {}
    /** Begin {@snippet : java.util.ArrayList<String> a = new java.util.ArrayList<>();
     *  a.add("q");} end. */
    public void showTypes() {}
    /** Begin {@snippet : List<String> items = List.of("a");} end. */
    public void showImport() {}
    /** Begin {@snippet : import java.util.List;
     *  List<String> items = List.of("ok");} end. */
    public void showWithImport() {}
    /** Begin {@snippet : own(42);
     *  DocSnips.own(3);
     *  check.DocSnips.own(2);} end. */
    public void showHost() {}
    /** Begin {@snippet : class Nested { int local(){return 3;} }
     *  Nested obj = new Nested();
     *  obj.local();} end. */
    public void showLocal() {}
    /** Begin {@snippet : if (ok) {
     *       String s = "<a>";
     *       System.out.println(s);
     *   }} end. */
    public void showNested() {}
    /** Begin {@snippet : int x = 1; // @highlight substring="x"
     *  int y = 2;} end. */
    public void showHighlight() {}
    /** Begin {@snippet : int secret = 42; // @replace substring="42" replacement="..."
     *  int later = 42;} end. */
    public void showReplace() {}
    /** Begin {@snippet : Thing foo; // @link substring="Thing" target="java.lang.String"} end. */
    public void showLink() {}
    /** Begin {@snippet region="inside" : int before = 1;
     *  // @start region="inside"
     *  int body = 42;
     *  // @end
     *  int after = 3;} end. */
    public void showRegion() {}
    /** Begin {@snippet region="x" : int y=1;} end. */
    public void showMissingRegion() {}
    /** Begin {@snippet file="doesnotexist.txt"} end. */
    public void showMissing() {}
    /** Begin {@snippet file="Example.java"} end. */
    public void showFile() {}
    /** Begin {@snippet class="Example" region="sample"} end. */
    public void showPart() {}
    /** Begin {@snippet file="test.txt"} end. */
    public void showTxt() {}
    /** Begin {@snippet } end. */
    public void showEmpty() {}
    /** Begin {@snippet :
     *       int a = 1;
     *         int b = 2;
     *
     *       int c = a+b;
     *  } end. */
    public void showMultiline() {}
    /** Begin {@snippet lang=text :
     *    String s = "hi";
     *    System.out.println(s);
     *  } end. */
    public void showStrings() {}
    /** Begin {@snippet : Object x = new Object();
     *  x.toString();} end. */
    public void showNew() {}
    /** Begin {@snippet : Runnable r = System.out::println;} end. */
    public void showReference() {}
}
