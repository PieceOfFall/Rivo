package nesting;

interface LocalContract<T> {
    T visitWidget(T value);
}

class WidgetManager {
    String startWidget(int i) {
        return "";
    }

    void outerAnchor(final int seed) {
        class LumenWorker implements LocalContract<String> {
            @Override public String visitWidget(String label) {
                return startWidget(seed) + label;
            }
            String linkWorker() { return visitWidget("local"); }
        }
        LocalContract<String> value = new LocalContract<String>() {
            @Override public String visitWidget(String input) { return startWidget(seed); }
            String linkWorker() { return visitWidget("inline"); }
        };
        new LumenWorker().linkWorker();
        value.visitWidget("value");
    }

    void secondAnchor() {
        class LumenWorker {
            String linkWorker() { return startWidget(-1); }
        }
        new LumenWorker().linkWorker();
    }

    class Emitter {
        Emitter() {}
        public String linkWorker() { return startWidget(5); }
    }
}

enum ModeFlag {
    FIRST {
        @Override String linkWorker() { return "first"; }
        String enumOnlyMarker() { return linkWorker(); }
    },
    OTHER;
    String linkWorker() { return "mode"; }
}
