package tester;

import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.stereotype.Component;
import org.springframework.stereotype.Controller;
import org.springframework.stereotype.Service;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RestController;

@Controller
public class MappedHooks {
    @GetMapping("/read") public String read() { return "read"; }
    @PostMapping("/write") public String write() { return "write"; }
    @Endpoint public String custom() { return "custom"; }
    @RequestMapping("/direct") public String direct() { return "direct"; }
    public String other() { return "other"; }
}

@RestController
class Rest {
    @GetMapping("/api") public String api() { return "api"; }
    void helper() {}
}

@RequestMapping("/custom")
@interface Endpoint {}

class OrdinaryHandler {
    @GetMapping("/loose") public String loose() { return "loose"; }
    @Endpoint public String indirect() { return "indirect"; }
    @Bean public Integer number() { return 1; }
    void helper() {}
}

@Configuration
class Settings {
    @Bean public String text() { return "text"; }
    void helper() {}
}

@Component class Entry { void helper() {} }
@Service class Storage { void helper() {} }
class Plain { void helper() {} }
