package demo;

public final class Mutual {
    private static int left(int n) {
        if (n == 0) {
            return 1;
        }
        return right(n - 1);
    }

    private static int right(int n) {
        return left(n - 1) + 1;
    }

    public static void main(String[] args) {
        System.out.println(left(1200));
    }
}
