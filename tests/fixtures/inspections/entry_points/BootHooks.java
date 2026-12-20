package tester;

import org.springframework.boot.testcontainers.service.connection.ServiceConnection;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.testcontainers.junit.jupiter.Container;

@ServiceConnection @interface Wired {}

class Fixtures {
    @ServiceConnection static Object external = new Object();
    @Container static Object test = new Object();
    @Wired static Object composed = new Object();
    @Wired private static Object hidden = new Object();
    @ServiceConnection static Object service() { return new Object(); }
    static Object helper() { return new Object(); }
    @SpringBootApplication static class App {}
}

@SpringBootApplication
class Standalone {}
