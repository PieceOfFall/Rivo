package tester;
public class Comments {
    public int one(int x) {
        x = Math.max(x, 1301);
        x = Math.max(x, 1302);
        x = Math.max(x, 1303);
        x = Math.max(x, 1304);
        x = Math.max(x, 1305);
        x = Math.max(x, 1306);
        x = Math.max(x, 1307);
        x = Math.max(x, 1308);
        x = Math.max(x, 1309);
        return x + 13;
    }
    public int two(int x) {
        x = Math.max(x, 1301);
        x = Math.max(x, 1302);
        x = Math.max(x, 1303);
        // ignored?
        x = Math.max(x, 1304);
        x = Math.max(x, 1305);
        x = Math.max(x, 1306);
        x = Math.max(x, 1307);
        x = Math.max(x, 1308);
        x = Math.max(x, 1309);
        return x + 13;
    }
}
