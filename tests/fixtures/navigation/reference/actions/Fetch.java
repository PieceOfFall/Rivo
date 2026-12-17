package actions;
class Fetch {
    Fetch() { constructed(); }
    Fetch(int n) { numbered(); }
    void Fetch() { requested(); }
    void Fetch(String s) { stored(); }
    void constructed() {}
    void numbered() {}
    void requested() {}
    void stored() {}
}
class Users {
    Fetch onlyNew() { return new Fetch(); }
    void onlyCall(Fetch f) { f.Fetch(); }
    void both() { Fetch f = new Fetch(); f.Fetch(); }
    void reverse(Fetch f) { f.Fetch(); new Fetch(); }
    void different(Fetch f) { f.Fetch("a"); new Fetch(7); }
    void many(Fetch f) { f.Fetch(); f.Fetch(); new Fetch(); }
}
class Memo {
    void Memo() { written(); }
    void written() {}
}
class Memos {
    void run() { Memo m = new Memo(); m.Memo(); }
}
