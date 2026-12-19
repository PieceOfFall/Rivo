package check;
class Event {
    Event(int value){}
    Event(int a, int b){}
    int tick(){return 0;}
}
abstract class Holder {
    abstract int read();
    abstract int length();
    Event field=new Event(length()){};
    Event simple(){return new Event(read());}
    Event nested(){return new Event(read()){};}
    Event mixed(){return new Event(read(), read()){
        int tick(){return read();}
    };}
    Event qualified(){return new Event(this.read()){
        int tick(){return Holder.this.read();}
    };}
    Event lexical(){int a = read();return new Event(a){};}
    Event inside(){return new Event(0){
        int local=read();
        {read();}
        int tick(){return read();}
    };}
    Event alsoInside(){return new Event(0){
        int tick(){return read()+read();}
    };}
    Event anonRead(){return new Event(0){
        int read(){return 0;}
        int tick(){return read();}
    };}
    Event first(){return new Event(second()){};}
    int second(){return 1;}
}
class Delegate extends Holder {
    int read(){return 2;}
    int length(){return 3;}
    Event pass(){return new Event(read()){};}
}
