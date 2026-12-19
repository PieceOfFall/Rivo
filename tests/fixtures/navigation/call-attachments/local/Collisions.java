package local;
import sample.Source;
import sample.Source.Inspector;
class Fixed implements Source {
    public int amount(){return 0;}
}
class Client {
    int work(Source x){return new Inspector(){
        public int read(){return x.amount();}
    }.read();}
    int inner(Source x){
        class Worker {int read(){return x.amount();}}
        return new Worker().read();
    }
    int other(Source x){
        class Worker {int read(){return x.amount();}
        }
        return new Worker().read();
    }
    int normal(Source x){return x.amount();}
    int same(java.util.Date d,Source x){return x.amount();}
    int same(java.sql.Date d,Source x){return x.amount();}
}
