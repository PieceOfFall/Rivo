package tester;
public class Controls {
    @SuppressWarnings("PointlessBitwiseExpression")
    long one(long x) { return 0xffffffff & x; }
    @SuppressWarnings("NegativeIntConstantInLongContext")
    long two(long x) { return 0xffffffff & x; }
    long both(long x) { return 0xffffffff & x; }
}
