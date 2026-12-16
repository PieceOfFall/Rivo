package nulls;

import org.jetbrains.annotations.Contract;
import org.jetbrains.annotations.Nullable;

public final class Holder {
    private String name;
    private final String initial;
    private volatile String pending;
    private static String shared;

    private Holder(String value) {
        name = value;
        initial = value;
        pending = value;
        shared = value;
    }

    public static Holder make(String[] args) {
        return new Holder(args.length > 0 ? args[0] : null);
    }

    @Nullable public String getName() { return this.name; }
    @Nullable public String read() { return name; }
    @Nullable public String getInitial() { return initial; }
    @Nullable public String getPending() { return pending; }
    @Nullable public static String getShared() { return shared; }
    @Nullable public String get(int index) { return index == 0 ? name : null; }
    @Nullable public String get() { return name; }
    @Nullable public String take() {
        String value = name;
        name = null;
        return value;
    }
    @Nullable @Contract(pure = true)
    public String trim() { return name == null ? null : name.trim(); }
    @Nullable @Contract(pure = true)
    public String lookup(int index) { return index == 0 ? name : null; }

    public void clear() { name = null; }
    public static void change(Holder input) { input.clear(); }
    public static void consume(Object o) { System.out.print(o); }
}
