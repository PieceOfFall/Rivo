package tester;
public class Arrow5 {
    public int first(int a, int b) {
        return switch(a) {
            case 5000 -> b;
            case 5001 -> b;
            case 5002 -> b;
            case 5003 -> b;
            case 5004 -> b;
            default -> a;
        };
    }
    public int second(int a, int b) {
        return switch(a) {
            case 5000 -> b;
            case 5001 -> b;
            case 5002 -> b;
            case 5003 -> b;
            case 5004 -> b;
            default -> a;
        };
    }
}
