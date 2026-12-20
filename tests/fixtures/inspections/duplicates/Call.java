package tester;
public class Call {
    public int one(int x) {
        x = Math.max(x, 301);
        x = Math.max(x, 302);
        x = Math.max(x, 303);
        x = Math.max(x, 304);
        x = Math.max(x, 305);
        x = Math.max(x, 306);
        x = Math.max(x, 307);
        x = Math.max(x, 308);
        x = Math.max(x, 309);
        return x + 3;
    }
    public int two(int x) {
        x = Math.min(x, 301);
        x = Math.min(x, 302);
        x = Math.min(x, 303);
        x = Math.min(x, 304);
        x = Math.min(x, 305);
        x = Math.min(x, 306);
        x = Math.min(x, 307);
        x = Math.min(x, 308);
        x = Math.min(x, 309);
        return x + 3;
    }
}
