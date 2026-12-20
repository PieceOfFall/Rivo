package tester;

import jakarta.annotation.Resource;
import org.aspectj.lang.annotation.After;
import org.aspectj.lang.annotation.Aspect;
import org.aspectj.lang.annotation.Pointcut;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.context.annotation.Bean;
import org.springframework.context.event.EventListener;
import org.springframework.stereotype.Component;
import org.springframework.stereotype.Service;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RequestMapping;

@Component @interface Managed {}
@Autowired @interface Wire {}
@EventListener @interface Listener {}

@Service
class Remote {
    @Autowired private Dependency dependency;
    @Resource private Dependency shared;
    @Wire private Dependency custom;
    Remote() {}
    @Bean public String publish() { return ""; }
    void helper() {}
}

@Managed
class Store {
    @Autowired(required = false) Dependency dependency;
    @Autowired static Dependency global;
    Store() {}
    @Listener public void onEvent(String event) {}
    void helper() {}
}

class Ordinary {
    @Autowired Dependency dependency;
    @GetMapping public static String statik() { return ""; }
    @RequestMapping public static String direct() { return ""; }
    void helper() {}
}

@Aspect
class Timing {
    @Pointcut("execution(* *..*(..))") public void unusedPoint() {}
    @After("execution(* *..*(..))") public void after() {}
    void helper() {}
}

interface Dependency {}
@Service class Special implements Dependency { void helper() {} }
@Service class Unwired { Unwired() {} void helper() {} }
