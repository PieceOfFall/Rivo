package test;

public class Entry {
    static String wrap(String value) {
        return value;
    }

    public static void main(String[] args) {
        Labels labels = new Labels();
        Api api = labels;
        int key = 7;
        System.out.print(api.label("Ada", key, 0) + ":" + labels.label("Lin", 5, 1)
                + ":" + labels.label(8) + ":" + wrap(/* outer */ wrap("OK")));
    }
}
