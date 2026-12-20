package tester;
public class Run2 {
    public int first(int a, int b) {
        switch(a) {
            case 20:
                b += 6000;
                b += 6001;
                break;
            default: return a;
        }
        return b;
    }
    public int second(int a, int b) {
        switch(a) {
            case 20:
                b += 6000;
                b += 6001;
                break;
            default: return a;
        }
        return b;
    }
}
