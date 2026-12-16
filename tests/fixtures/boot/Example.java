package test;

import java.io.InputStream;
import java.util.Properties;
import org.springframework.boot.autoconfigure.EnableAutoConfiguration;
import org.springframework.boot.autoconfigure.condition.ConditionalOnClass;
import org.springframework.boot.autoconfigure.condition.ConditionalOnMissingClass;
import org.springframework.boot.autoconfigure.condition.ConditionalOnProperty;
import org.springframework.context.annotation.AnnotationConfigApplicationContext;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.core.env.PropertiesPropertySource;

@Configuration(proxyBeanMethods = false)
@EnableAutoConfiguration(exclude = Excluded.class)
public class Example {
    public static void main(String[] args) throws Exception {
        Properties properties = new Properties();
        try (InputStream input = Example.class.getResourceAsStream("/application.properties")) {
            properties.load(input);
        }
        try (AnnotationConfigApplicationContext context = new AnnotationConfigApplicationContext()) {
            context.getEnvironment().getPropertySources().addFirst(
                    new PropertiesPropertySource("sample", properties));
            context.register(Example.class);
            context.refresh();
            for (String name : new String[]{"Enabled", "Disabled", "Excluded"}) {
                System.out.println(name + "=" + context.containsBean(name));
            }
        }
    }
}

@Configuration(proxyBeanMethods = false)
@ConditionalOnClass(String.class)
@ConditionalOnProperty(prefix = "sample", name = "enabled", havingValue = "yes", matchIfMissing = true)
class Enabled {
    @Bean("Enabled")
    String enabled() { return "enabled"; }
}

@Configuration(proxyBeanMethods = false)
@ConditionalOnMissingClass("java.lang.String")
class Disabled {
    @Bean("Disabled")
    String disabled() { return "disabled"; }
}

@Configuration(proxyBeanMethods = false)
class Excluded {
    @Bean("Excluded")
    String excluded() { return "excluded"; }
}
