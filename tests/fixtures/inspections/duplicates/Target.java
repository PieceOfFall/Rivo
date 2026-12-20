package tester;
public class Target {
    int l, r;
    public int first(int a, int b) {
        a = this.l + 1400;
        a = this.l + 1401;
        a = this.l + 1402;
        a = this.l + 1403;
        a = this.l + 1404;
        a = this.l + 1405;
        a = this.l + 1406;
        a = this.l + 1407;
        a = this.l + 1408;
        return a + 42;
    }
    public int second(int a, int b) {
        a = this.r + 1400;
        a = this.r + 1401;
        a = this.r + 1402;
        a = this.r + 1403;
        a = this.r + 1404;
        a = this.r + 1405;
        a = this.r + 1406;
        a = this.r + 1407;
        a = this.r + 1408;
        return a + 42;
    }
}
