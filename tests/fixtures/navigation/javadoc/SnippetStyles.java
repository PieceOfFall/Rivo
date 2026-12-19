package check;
import java.util.List;
public class DocSnips {
    public static void own(int x) {}
    /** Begin {@snippet : String value = "x";} end. */
    public void showIntro() {}
    /** Begin {@snippet :
     *   // @start region="one"
     *   int a=1;
     *   // @end
     *   int b=2;
     * } end. */
    public void showRegion() {}
    /** Begin {@snippet region="one" :
     *   // @start region="one"
     *   int a=1;
     *   // @end
     *   int b=2;
     * } end. */
    public void showRegionFirst() {}
    /** Begin {@snippet region="one" :
     *   int a = 3; // @start region="one"
     *   int b = 4; // @end
     *   int c = 5;
     * } end. */
    public void showRegionLine() {}
    /** Begin {@snippet region="one" :
     *   int a = 3; // @start region="one" :
     *   int b = 4; // @end
     *   int c = 5;
     * } end. */
    public void showRegionOther() {}
    /** Begin {@snippet :
     *   String s = "yes"; // @highlight substring="s"
     *   String t = "ok";} end. */
    public void showMulti() {}
    /** Begin {@snippet :
     *    // @replace substring="22" replacement="number" :
     *    int a = 22;
     *    int b = 22;
     * } end. */
    public void showNext() {}
    /** Begin {@snippet : int x = 27; // @replace regex="([0-9]+)" replacement="$1L"} end. */
    public void showRegex() {}
    /** Begin {@snippet : int a = 1; // @replace replacement="..."
     *  int b=2;} end. */
    public void showAll() {}
    /** Begin {@snippet : call(1); // @link substring="call" target="java.lang.Math#abs(int)"} end. */
    public void showLinkMethod() {}
    /** Begin {@snippet : T name; // @link substring="T" target="Missing"} end. */
    public void showLinkBad() {}
    /** Begin {@snippet : int label; // @link substring="label" target="java.lang.String" type="linkplain"} end. */
    public void showLinkPlain() {}
    /** Begin {@snippet : int num1 = 1; // @replace substring="num" replacement="key" @replace substring="1" replacement="2"} end. */
    public void showTwice() {}
    /** Begin {@snippet :
     *    // @replace substring="int" replacement="long" region="vals"
     *    int a=1;
     *    int b=2;
     *    // @end
     *    int c=3;} end. */
    public void showMarkRegion() {}
    /** Begin {@snippet lang="text" :
     *    text <b>bold</b> &amp; ok.
     *        5 > 2
     *  } end. */
    public void showText() {}
    /** Begin {@snippet lang="text" :
     *   abc
     *   // @start region="one"
     *   more
     *   // @end
     * } end. */
    public void showNonJava() {}
    /** Begin {@snippet lang=text : a // @replace substring="a"} end. */
    public void showInvalid() {}
    /** Begin {@snippet  : } end. */
    public void showIncomplete() {}
    /** Begin {@snippet id="sample" : int i=42;} end. */
    public void showId() {}
    /** Begin {@snippet  : own(1);} end. */
    public void showHost() {}
    /** Begin {@snippet file="../Secret.txt"} end. */
    public void showPath() {}
    /** Begin {@snippet class="Missing"} end. */
    public void showMissingClass() {}
    /** Begin {@snippet file="missing.txt" : int i=1;} end. */
    public void showMixed() {}
}
