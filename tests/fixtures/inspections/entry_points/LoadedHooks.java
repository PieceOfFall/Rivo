package tester;

import static api.Catalog.select;
import api.Scene;
import api.Route;

@Scene
class LoadedHooks {
    @Route public String endpoint() { return "ok"; }
    public void helper() { select("value"); }
}

class Unrelated {
    public void helper() { select("other"); }
}
