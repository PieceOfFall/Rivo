package foreign;
public class Library {
    public static int evaluate(Metric<String> metric){ return metric.measure(); }
    public static int frame(Frame frame){ return frame.measure(); }
    public static int builtin(BuiltIn b){ return b.measure(); }
    public static void call(Frame frame){ frame.close(); }
    public static void push(Metric<String> bag){ bag.put("hello"); }
    public static void alias(Frame frame) { call(frame); }
}
