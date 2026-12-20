package tester;
public class Arrow4 {
    public int first(int a, int b) {
        return switch(a) {
            case 4000 -> b;
            case 4001 -> b;
            case 4002 -> b;
            case 4003 -> b;
            default -> a;
        };
    }
    public int second(int a, int b) {
        return switch(a) {
            case 4000 -> b;
            case 4001 -> b;
            case 4002 -> b;
            case 4003 -> b;
            default -> a;
        };
    }
}
