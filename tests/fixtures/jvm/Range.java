package sample;

public final class Range {
    int field = 7;
    static int COUNT = 2;
    void track(int[] a, String s) {
        int total = a[0];
        total += a[1];
        total += a[2];
        total += a[3];
        total += a[4];
        total += a[5];
        total += a[6];
        total += a[7];
        total += a[8];
        total += a[9];
        total += a[10];
        total += this.field;
        total += field + COUNT;
        total += s.length();
        System.out.println(total);
    }
    public static void main(String[] args) {
        Range demo = new Range();
        demo.track(new int[]{1,2,3,4,5,6,7,8,9,10,11}, "abc");
    }
}
