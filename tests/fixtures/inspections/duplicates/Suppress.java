package tester;
public class Suppress {
    @SuppressWarnings("DuplicatedCode")
    public int first(int a, int b) {
        a += 1800;
        a += 1801;
        a += 1802;
        a += 1803;
        a += 1804;
        a += 1805;
        a += 1806;
        a += 1807;
        a += 1808;
        return a + 42;
    }
    public int second(int a, int b) {
        a += 1800;
        a += 1801;
        a += 1802;
        a += 1803;
        a += 1804;
        a += 1805;
        a += 1806;
        a += 1807;
        a += 1808;
        return a + 42;
    }
}
