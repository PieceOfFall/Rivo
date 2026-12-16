package demo;

public class Choices {
    static int choose(int n) {
        switch (n) {
            case 1: return 1;
            case 2: return 2;
            default: return -1;
        }
    }

    static int skipped(int n) {
        if (n > 3) return 3;
        switch (n) {
            case 1: return 4;
            case 9: return 9;
            default: return -1;
        }
    }

    public static void main(String[] args) {
        System.out.println(choose(1) + choose(2));
    }
}
