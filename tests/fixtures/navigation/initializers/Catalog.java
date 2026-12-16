package sample;
class Origin {
    static int number(int n){return n;}
}
class Catalog {
    static int value = Origin.number(1);
    static int nested = value + value;
    static { value++; }
    int count = Origin.number(2);
    int init = count;
    int override;
    Catalog() { override = value; }
    Catalog(int n) { count = n; }
    int sum(){ return value + value; }
    int getCount(){ return this.count; }
    void write(int n) { value = n; }
    void update(){ count += 1; }
    int shadow(int value){ return value; }
    int next(){ return sum() + nested; }
    static class Reader {
        int from(Catalog input){return input.count + Catalog.value;}
    }
}
class Other {
    static int value = 12;
    int unrelated(){return value;}
    int read(Catalog input){return input.count + Catalog.nested;}
}
