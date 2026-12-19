package sample;
public interface Source {
    int amount();
    abstract class Inspector {public abstract int read();}
    class Uses {
        int first(Source x){return new Inspector(){
            public int read(){return x.amount()+x.amount();}
        }.read();}
        int second(Source x){return new Inspector(){
            public int read(){return x.amount();}
        }.read();}
        int inner(Source x){
            class Worker {int read(){return x.amount();}}
            return new Worker().read();
        }
        int normal(Source x){return x.amount();}
        int same(java.util.Date d,Source x){return x.amount();}
        int same(java.sql.Date d,Source x){return x.amount();}
    }
}
