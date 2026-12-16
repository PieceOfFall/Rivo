import java.util.Arrays;
import org.springframework.cloud.gateway.filter.GatewayFilter;
import org.springframework.cloud.gateway.filter.factory.*;
import org.springframework.cloud.gateway.handler.predicate.*;
import org.springframework.http.HttpMethod;
import org.springframework.mock.http.server.reactive.MockServerHttpRequest;
import org.springframework.mock.web.server.MockServerWebExchange;
import reactor.core.publisher.Mono;
import org.springframework.web.server.ServerWebExchange;

public class GatewayProbe {
    private static ServerWebExchange apply(ServerWebExchange exchange, GatewayFilter filter) {
        ServerWebExchange[] result = { null };
        filter.filter(exchange, next -> { result[0] = next; return Mono.empty(); }).block();
        return result[0];
    }

    public static void main(String[] args) {
        String path = args[0];
        String method = args[1];
        String operation = args[2];
        ServerWebExchange exchange = MockServerWebExchange.from(
            MockServerHttpRequest.method(HttpMethod.valueOf(method), path));
        PathRoutePredicateFactory.Config patterns = new PathRoutePredicateFactory.Config();
        patterns.setPatterns(Arrays.asList("/public/{id}", "/api/**"));
        MethodRoutePredicateFactory.Config methods = new MethodRoutePredicateFactory.Config();
        methods.setMethods(HttpMethod.GET, HttpMethod.HEAD);
        if (!new PathRoutePredicateFactory().apply(patterns).test(exchange)
            || !new MethodRoutePredicateFactory().apply(methods).test(exchange)) {
            System.out.println("NO_MATCH");
            return;
        }
        if (operation.equals("strip")) {
            StripPrefixGatewayFilterFactory.Config strip = new StripPrefixGatewayFilterFactory.Config();
            strip.setParts(1);
            exchange = apply(exchange, new StripPrefixGatewayFilterFactory().apply(strip));
            PrefixPathGatewayFilterFactory.Config prefix = new PrefixPathGatewayFilterFactory.Config();
            prefix.setPrefix("/backend/rest");
            exchange = apply(exchange, new PrefixPathGatewayFilterFactory().apply(prefix));
        } else if (operation.equals("set")) {
            SetPathGatewayFilterFactory.Config set = new SetPathGatewayFilterFactory.Config();
            set.setTemplate("/items/{id}");
            exchange = apply(exchange, new SetPathGatewayFilterFactory().apply(set));
        } else {
            RewritePathGatewayFilterFactory.Config re = new RewritePathGatewayFilterFactory.Config();
            re.setRegexp("/public/(?<code>[0-9]+)");
            re.setReplacement("/items/${code}");
            exchange = apply(exchange, new RewritePathGatewayFilterFactory().apply(re));
        }
        System.out.println(exchange.getRequest().getURI().getRawPath());
    }
}
