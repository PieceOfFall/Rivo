package services;
public class Factory {
    public static Hook provider() {return null;}
    public static Hook provider(int arg) {System.out.print(arg); return null;}
    public static Hook obtain() {return null;}
}
