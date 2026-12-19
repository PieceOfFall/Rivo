package api;
public enum Levels {
    FIRST { @Override public Item run(){return null;} },
    SECOND;
    protected static class Shield {}
    protected Item show(Item p){return p;}
    public Shield shield;
    public Item run(){return null;}
}
class Item {}
