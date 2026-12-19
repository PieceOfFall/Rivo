package check;
class Upper {
    static int target(){return 0;}
    int[] enter(int n, String name) {
        class First {
            { target(); }
            static class Second {
                { target(); }
                int y=target();
                int read(){return target();}
            }
            int value(){return new Second().read();}
        }
        return new int[]{new First().value()};
    }
    Object next() {
        class Explicit { Explicit(int x){target();} }
        return new Explicit(1);
    }
    int overloaded(int x){ class Part { {target();} }return x;}
    int overloaded(float x){ class Part { {target();} }return (int)x;}
    static class Nested {
        int read(){return target();}
        Object make(){ class Local{class Member{int value(){return target();}}}return new Local();}
    }
}
