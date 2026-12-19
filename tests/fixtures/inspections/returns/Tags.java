package tester;
import org.assertj.core.util.*;
public class Tags {
    @CanIgnoreReturnValue public int util(){return 1;}
    @org.assertj.core.annotation.CanIgnoreReturnValue public int newer(){return 1;}
    @com.google.errorprone.annotations.CanIgnoreReturnValue public int original(){return 1;}
    @unrelated.CanIgnoreReturnValue public int unrelated(){return 1;}
    @foo.Test public int foo(){return 2;}
    @org.junit.jupiter.api.Test public int jupiter(){return 2;}
    @org.junit.Test public int junit(){return 2;}
    @tester.Override public int myOverride(){return 3;}
    @java.lang.Override public int override(){return 3;}
    @tester.Deprecated public int myDeprecated(){return 4;}
    /** @deprecated old */ private int older(){return 5;}
    /** Text @deprecated old */ private int inline(){return 6;}
    @java.lang.Deprecated private int deprecated(){return 7;}
    public void call(){util();newer();original();unrelated();foo();jupiter();junit();myOverride();override();myDeprecated();older();inline();deprecated();}
}
@interface Override {}
@interface Deprecated {}
