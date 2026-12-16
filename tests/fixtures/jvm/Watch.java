package sample;

public class Watch {
    public static class Box {
        public String name = "Ada";
        public int count = 12;
        public Box child;
        public int[] cells = {3, 4, 5};
    }
    public static int calls;
    private static int sideEffect() {
        calls++;
        return 0;
    }
    private static void show(Box box, String[] args) {
        int i = 1;
        String item = args[0];
        int[] values = box.cells;
        int value = values[i];
        if (box.count > 0 && args.length > 0) {
            System.out.println(item + args[1] + values[0] + box.name);
            System.out.println(values[i + 1] + box.child.count);
            System.out.println(values[sideEffect()]);
        }
        System.out.println(calls);
    }
    public static void main(String[] args) {
        Box box = new Box();
        box.child = new Box();
        show(box, args);
    }
}
