package tester;
public class Wrapper {
    public int one(int x) {
        if (x < 0) {
            x = Math.max(x, 1201);
            x = Math.max(x, 1202);
            x = Math.max(x, 1203);
            x = Math.max(x, 1204);
            x = Math.max(x, 1205);
            x = Math.max(x, 1206);
            x = Math.max(x, 1207);
            x = Math.max(x, 1208);
            x = Math.max(x, 1209);
        }
        return x + 12;
    }
    public int two(int x) {
        x = Math.max(x, 1201);
        x = Math.max(x, 1202);
        x = Math.max(x, 1203);
        x = Math.max(x, 1204);
        x = Math.max(x, 1205);
        x = Math.max(x, 1206);
        x = Math.max(x, 1207);
        x = Math.max(x, 1208);
        x = Math.max(x, 1209);
        return x + 12;
    }
}
