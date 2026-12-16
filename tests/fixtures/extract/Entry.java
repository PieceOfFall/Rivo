package sample;

import java.io.IOException;
import java.io.Reader;
import java.io.StringReader;

public class Entry {
    private int scale = 2;
    private int steps;

    private int total(int base, int[] values) {
        int offset = base + 1;
        int result = 0;
        for (int value : values) {
            if (value < 0) continue;
            result += value * this.scale + offset;
            steps++;
        }
        return result + base;
    }

    private static int change(int n, int... values) {
        if (n > 0) n += values[0]++;
        return n;
    }

    private static <T extends CharSequence> T read(T label, Reader in) throws IOException {
        if (in.read() < 0) return null;
        return label;
    }

    private void append(StringBuilder log, boolean skip) {
        if (skip) {
            log.append("😀");
            return;
        }
        log.append("运行");
    }

    private void shift(int[] data) {
        for (int i = 0; i < data.length; i++) {
            int amount = data[i] * steps;
            data[i] += amount;
        }
    }

    public static void main(String[] args) throws IOException {
        Entry demo = new Entry();
        int[] data = {3, -1, 6};
        StringBuilder log = new StringBuilder();
        log.append(demo.total(4, data)).append('/').append(demo.steps).append('/');
        log.append(change(8, data)).append('/').append(data[0]).append('/');
        log.append(read("ok", new StringReader("x"))).append('/');
        log.append(read("ignored", new StringReader(""))).append('/');
        demo.append(log, true);
        demo.append(log, false);
        demo.shift(data);
        System.out.print(log + "/" + java.util.Arrays.toString(data));
    }
}
