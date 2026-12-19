package api;
public interface Service {
    Hidden byName();
    void set(Hidden[] h);
    default Hidden normal(Hidden x) {return x;}
    private Hidden privateOnly(Hidden x) {return x;}
    Hidden CONST=null;
    class State {}
    State valid();
    class Other { public Hidden data; }
}
