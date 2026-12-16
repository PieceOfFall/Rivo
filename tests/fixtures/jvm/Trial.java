package demo;
public class Trial {
    public static int twice(int n) {
        int value = n * 2;
        return value;
    }
    public static void main(String[] args) {
        for (int i = 0; i < 4; i++) {
            System.out.println(twice(i));
        }
        if (args.length > 0) {
            System.out.println(args[0]);
        }
    }
}
