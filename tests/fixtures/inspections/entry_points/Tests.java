package tester;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;
import java.lang.annotation.*;
@Retention(RetentionPolicy.RUNTIME)
@Test @interface LocalTest {}
class Tests {
    @Test public void testName() {}
    @BeforeEach void init() {}
    @BeforeAll static void setup() {}
    @ParameterizedTest @ValueSource(strings={"A"}) void values(String ignoredItem, int count) {}
    @ParameterizedTest @ValueSource(strings={"A"}) void one(String foo) {}
    @LocalTest void custom() {}
    public void regular() {}
}
class NameOnly {
    public void suite() {}
    public void setUp() {}
    public void tearDown() {}
    public void testWithoutAnnotation() {}
}
