package tester;

import org.junit.jupiter.api.Nested;
import org.junit.jupiter.api.Test;

public class NestedHooks {
    @Nested class Direct {
        @Test void run() {}
        @Test private void hidden() {}
        @Test static void utility() {}
        void helper() {}
    }
    @Group class Composed {
        @Test void run() {}
        void helper() {}
    }
    class Ordinary {
        @Test void run() {}
    }
    @Nested private class Hidden {
        @Test void run() {}
    }
    @Nested static class Separate {
        @Test void run() {}
    }
    @Nested class NoTests {
        void helper() {}
    }
    @Nested class Deep {
        @Nested class Inner {
            @Test void run() {}
        }
    }
}

@Nested @interface Group {}
