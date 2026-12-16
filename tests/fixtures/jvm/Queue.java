package callbacks;

interface Action { void accept(int value); }
class Queue {
    static void record(int v) {}
    static void flush(int v) {}
    static { new Action() {
        public void accept(int v) { logOnlyHere(v); }
        void logOnlyHere(int v) { record(v); }
    }.accept(1); }
    final Action first = new Action() {
        public void accept(int v) { record(v); }
    };
    void dispatch(int n) {
        Action next = new Action() {
            public void accept(int v) { flush(v + n); }
        };
        next.accept(n);
    }
    void direct() {
        new Action() {
            public void accept(int v) { record(v); }
            void localOnly() { accept(1); }
        }.localOnly();
    }
    void deferred() {
        Action later = n -> record(n);
        later.accept(2);
    }
    void send() { first.accept(1); }
}
enum Phase implements Action {
    ONE { public void accept(int v) { Queue.record(v); } },
    TWO {
        public void accept(int v) { report(v); }
        void report(int v) { Queue.flush(v); }
    };
    void start() { accept(1); }
}
