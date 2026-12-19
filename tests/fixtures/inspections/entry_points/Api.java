package tester;
public class Api {
    public Api() {}
    public Api(int n) {System.out.print(n);}
    public static class NestedApi {}
    protected static class ProtectedApi {}
    private static class PrivateApi {}
    static class PackageApi {}
    public class InnerApi {}
    public static void runApi() {}
    public void memberApi() {}
    public static String provider() {return "x";}
}
class SideApi {
    public static class AmbientApi {}
}
