package tester;
public final class Properties {
    public static boolean isAvailable(String key) {return key!=null;}
    public static boolean isUseful(String key) {return key!=null;}
    public boolean isWise() {return false;}
    public boolean isNice(String key) {return key!=null;}
    public Boolean isReady() {return true;}
    public static boolean isQuick() {return true;}
    public static int getTotal() {return 1;}
    public void setValues(int size) {System.out.print(size);}
    public int setNum(int num) {return num;}
}
