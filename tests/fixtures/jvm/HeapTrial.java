package demo;
public class HeapTrial {
    static HeapTrial root;
    String label;
    int count;
    int[] data = {1, 2};
    HeapTrial next;
    HeapTrial(String label) {
        this.label = label;
    }
    int total() {
        return data[1] + count;
    }
    public static void main(String[] args) {
        root = new HeapTrial("root");
        root.next = new HeapTrial("child");
        HeapTrial child = root.next;
        System.out.println(child.label + ":" + child.total());
    }
}
