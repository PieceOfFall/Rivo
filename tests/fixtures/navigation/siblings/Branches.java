package sample;
interface Target { void act(); }
interface Extension extends Target {}
class Branches implements Target {
    public void act() {}
    void plain() { act(); }
}
class First extends Branches {
    public void act() {}
    void own() { act(); }
}
class Second extends Branches {
    void implicit() { act(); }
    void explicit() { this.act(); }
    void peer(Second s) { s.act(); }
    void parent() { super.act(); }
    void mixed(Second other) { act(); this.act(); other.act(); }
    void call() { implicit(); explicit(); }
}
class Third extends Second implements Extension {
    void bare() { act(); }
    void self() { this.act(); }
}
class Unrelated implements Target {
    public void act() {}
    void own() { act(); }
}
class Clients {
    void through(Target target) { target.act(); }
    void left(First f) { f.act(); }
    void right(Second s) { s.act(); }
    void child(Third t) { t.act(); }
    void other(Unrelated u) { u.act(); }
}
