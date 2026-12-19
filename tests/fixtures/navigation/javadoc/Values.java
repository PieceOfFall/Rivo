package check;
public class Values {
    /** Here {@value} and {@value #FLAG} or {@value FLAG} */
    public static final int FLAG=31;
    public static int changing=5;
    public static final String word="Abc\"<b> & \u03a0";
    public static final char ch='\141';
    public static final double real=6.0;
    public static final float special=3.14f;
    public static final long wide=12L;
    public static final boolean yes=3<4;
    public static final Integer boxed=42;
    public static final String other="word " + FLAG;
    public static final String run=String.valueOf(FLAG);
    public static int x=changing+3;
    public static int y=FLAG+3;
    public static int z=FLAG<<3;
    public static final String compound=word+'-'+3+4;
    /** {@value FLAG} {@value Values#FLAG} {@value #FLAG} {@value #changing} {@value #x} {@value #y} {@value #z} */
    public void showNumbers() {}
    /** {@value #word} {@value #ch} {@value #real} {@value #special} {@value #wide} {@value #yes} {@value #boxed} */
    public void showPrimitives() {}
    /** {@value #other} {@value #run} {@value #compound} {@value #notHere} */
    public void showStrings() {}
    /** {@value %04d #FLAG} {@value %x #FLAG} {@value %s #other} {@value "%.1f" #real} */
    public void showFormatted() {}
    /** {@value java.lang.Byte#MIN_VALUE} {@value Integer#MIN_VALUE} {@value java.lang.Long#MAX_VALUE} {@value Double#NaN} {@value Character#MAX_VALUE} */
    public void showPlatform() {}
}
