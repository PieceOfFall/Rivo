package demo;

import java.util.Arrays;
import java.util.List;

public class Entry {
    private static int calls;
    private static int compute(int n) {
        calls++;
        return n * 2;
    }
    private static int score(int n) {
        return compute(n) + compute(n);
    }
    private static int delta(int n, int[] base) {
        return base[0] + n * 3;
    }
    private static String normalize(List<String> names) {
        return /* 🌿 */ names.get(0).trim().toUpperCase(java.util.Locale.ROOT);
    }
    private static <T> T first(List<T> items) {
        return items.get(0);
    }
    private static String number(int value) { return "i" + value; }
    private static String number(long value) { return "l" + value; }
    private static String sum(int a, long b) {
        return number(a + b);
    }
    private static boolean accepts(String text) {
        if (text != null) {
            return text.length() > 1;
        }
        return false;
    }
    public static void main(String[] args) {
        List<String> input = Arrays.asList("  rivo ");
        System.out.print(score(3) + "/" + calls + "/" + delta(2, new int[]{4}) + "/"
             + normalize(input) + "/" + first(input).trim() + "/" + sum(2, 5L) + "/"
             + accepts(null) + "/" + accepts("ok"));
    }
}
