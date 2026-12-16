import java.net.URI;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.concurrent.atomic.AtomicReference;

import org.springframework.beans.factory.support.DefaultListableBeanFactory;
import org.springframework.boot.convert.ApplicationConversionService;
import org.springframework.cloud.gateway.config.GatewayProperties;
import org.springframework.cloud.gateway.filter.FilterDefinition;
import org.springframework.cloud.gateway.filter.GatewayFilter;
import org.springframework.cloud.gateway.filter.factory.PrefixPathGatewayFilterFactory;
import org.springframework.cloud.gateway.filter.factory.StripPrefixGatewayFilterFactory;
import org.springframework.cloud.gateway.handler.predicate.PathRoutePredicateFactory;
import org.springframework.cloud.gateway.handler.predicate.PredicateDefinition;
import org.springframework.cloud.gateway.route.Route;
import org.springframework.cloud.gateway.route.RouteDefinition;
import org.springframework.cloud.gateway.route.RouteDefinitionRouteLocator;
import org.springframework.cloud.gateway.support.ConfigurationService;
import org.springframework.mock.http.server.reactive.MockServerHttpRequest;
import org.springframework.mock.web.server.MockServerWebExchange;
import org.springframework.web.server.ServerWebExchange;
import reactor.core.publisher.Flux;
import reactor.core.publisher.Mono;

public final class DefaultOrderProbe {
    public static void main(String[] args) {
        RouteDefinition definition = new RouteDefinition();
        definition.setId("mixed");
        definition.setUri(URI.create("lb://inventory"));
        definition.setPredicates(Collections.singletonList(new PredicateDefinition("Path=/public/**")));
        definition.setFilters(Arrays.asList(new FilterDefinition("StripPrefix=1"),
                                            new FilterDefinition("PrefixPath=/local")));
        GatewayProperties properties = new GatewayProperties();
        properties.setDefaultFilters(Arrays.asList(new FilterDefinition("PrefixPath=/front"),
                                                   new FilterDefinition("PrefixPath=/global")));
        ConfigurationService config = new ConfigurationService(
            new DefaultListableBeanFactory(), ApplicationConversionService::getSharedInstance, () -> null);
        RouteDefinitionRouteLocator locator = new RouteDefinitionRouteLocator(
            () -> Flux.just(definition), Collections.singletonList(new PathRoutePredicateFactory()),
            Arrays.asList(new PrefixPathGatewayFilterFactory(), new StripPrefixGatewayFilterFactory()),
            properties, config);
        Route route = locator.getRoutes().blockFirst();
        ServerWebExchange exchange = MockServerWebExchange.from(MockServerHttpRequest.get("/public/item/42"));
        List<GatewayFilter> filters = route.getFilters();
        for (GatewayFilter filter : filters) {
            AtomicReference<ServerWebExchange> next = new AtomicReference<>();
            filter.filter(exchange, request -> {
                next.set(request);
                return Mono.empty();
            }).block();
            exchange = next.get();
            System.out.println(exchange.getRequest().getURI().getRawPath());
        }
    }
}
