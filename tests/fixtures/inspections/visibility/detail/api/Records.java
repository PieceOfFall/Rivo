package api;
public record Records(Choice key) {
    public Records(Choice key){this.key=key;}
    protected Failure find(){return null;}
    public Choice key(){return key;}
}
