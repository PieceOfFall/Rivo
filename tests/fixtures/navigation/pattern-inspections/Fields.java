package check;
public class Fields {
    private int shadow = 1;
    private int shared = 2;
    private int sample = 4;
    private int other = 5;
    private int outer = 6;
    private int nested = 7;
    private int inline = 8;
    private int multi = 9;
    private int assign;
    private int after;
    private int conditional;
    private int complex;
    private int readBefore;
    private int noRead;
    private Object mutable=null;
    private String empty=null;
    private int updated=1;
    private int replace=2;
    private String written="s";
    public int shadow(){int shadow=10;return shadow+1;}
    public int shared(int shared){return this.shared + shared;}
    public int sample(){return sample+1;}
    public int again(){int sample=42;return sample;}
    public int other(Fields instance){return instance.other;}
    public class Child{
        public int outer(){return Fields.this.outer;}
        public int nested(){return nested;}
    }
    public java.util.function.IntSupplier inline(){return () -> inline;}
    public int multi(int x){return multi+x;} public int second(){return multi;}
    public int assign(){assign=1;return assign;}
    public int after(int x){int y=x+1;after=y;return after;}
    public int conditional(boolean b){if (b) conditional=7; return conditional;}
    public int complex(boolean b){if (b) complex=7;else complex=8; return complex;}
    public int readBefore(){readBefore=readBefore+1;return readBefore;}
    public void noRead(){noRead=7;}
    public Object mutable(){return mutable;}
    public String empty(){return empty;}
    public int updated(){return updated++;}
    public int replace(){replace=5;return replace;}
    public String written(){String s=written;written="y";return s;}
}