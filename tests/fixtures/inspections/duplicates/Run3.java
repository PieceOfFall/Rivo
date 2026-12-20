package tester;
public class Run3 {
    public int first(int a, int b) {
        switch(a) {
            case 30:
                b += 9000;
                b += 9001;
                b += 9002;
                break;
            default: return a;
        }
        return b;
    }
    public int second(int a, int b) {
        switch(a) {
            case 30:
                b += 9000;
                b += 9001;
                b += 9002;
                break;
            default: return a;
        }
        return b;
    }
}
