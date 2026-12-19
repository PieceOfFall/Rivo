package tester;
import org.junit.jupiter.api.Test;
class AnnotationOnly {
    @Test void single() {}
}
class NonTest {
    @org.junit.Test void other() {}
}
class Junit4Hidden {
    @org.junit.Test public void hidden() {}
}
class JustBefore {
    @org.junit.jupiter.api.BeforeEach public void hook() {}
}
class Empty {
    @org.junit.jupiter.api.Test private void privateTest() {}
}
class User {
    @TestMarker public void custom() {}
}
@interface TestMarker {}
