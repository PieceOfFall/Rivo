package demo;

public final class Deep {
    private static int descend(int n) {
        if (n > 0) {
            return 1 + descend(n - 1);
        }
        return 0;
    }

    public static void main(String[] args) {
        System.out.println(descend(520));
        System.out.print("finished");
    }
}
