package check;
class Wrapper {
    Wrapper(int x){}
    int action(){return 4;}
}
class Outer {
    Outer(Wrapper w,int a){}
}
class Holder {
    static int signal(){return 5;}
    static final int K=signal();
    Wrapper plain(){return new Wrapper(signal());}
    Wrapper qualified(){return new Wrapper(Holder.signal()){};}
    Wrapper block(){return new Wrapper(K){
        {signal();}
        int part=signal();
        public int action(){return signal();}
    };}
    Outer nested(){return new Outer(new Wrapper(signal()){},signal()){};}
    Outer ordinary(){return new Outer(new Wrapper(signal()){},signal());}
    Wrapper within(){return new Wrapper(signal()){
        public int action(){return new Wrapper(signal()).action();}
    };}
    int sequential(){Wrapper w=new Wrapper(signal()){};return signal();}
    Wrapper func(){return new Wrapper(((java.util.function.IntSupplier) Holder::signal).getAsInt()){};}
}
