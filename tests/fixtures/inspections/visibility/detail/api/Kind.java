package api;
public enum Kind {
    SINGLE;
    protected static class Inner {}
    protected Failure api;
    public Inner item;
    public Failure publicMethod(Failure f){return f;}
}
