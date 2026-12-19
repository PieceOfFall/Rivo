package tester;
import javax.ws.rs.GET;
import javax.annotation.PostConstruct;
import javax.annotation.Generated;
@GET class Endpoint {
    public int exposed;
    public void other(int x) {}
}
class MethodEndpoint {
    @GET public void request(int id) {}
    public void peer(int arg) {}
}
class Init {
    @PostConstruct public void begin(int count) {}
    @PostConstruct private void start() {}
    private int field;
}
class Parameter {
    public void accept(@GET String value, String ordinary) {}
}
@Generated("x") class Automatic {
    public int data;
    public void added(int val) {}
}
class Synthetic {
    @Generated("v") public void created(int raw) {}
    public void plain(int number) {}
}
