"""Measure offline Maven, Spring Boot and external symbol queries through MCP."""
import argparse
import json
import os
from pathlib import Path
import tempfile
import time

from roundtrip import estimate
from stdio import Server, elapsed


JAVA8 = [
    ('DataSourceAutoConfiguration', 'jdbc/DataSourceAutoConfiguration.class'),
    ('org.springframework.boot.autoconfigure.jdbc.DataSourceAutoConfiguration',
     'jdbc/DataSourceAutoConfiguration.class'),
    ('SpringApplication.run', 'boot/SpringApplication.class'),
    ('java.lang.String.charAt', 'lang/String.java'),
    ('java.util.stream.Collectors.toList', 'stream/Collectors.java'),
    ('JdbcTemplate', 'core/JdbcTemplate.class'),
    ('lOcalDateTime', 'time/LocalDateTime.java'),
    ('MapperScannerConfigurer', 'mapper/MapperScannerConfigurer.class'),
    ('registerSingleton', 'config/SingletonBeanRegistry.class'),
    ('parseUnsignedLong', 'lang/Long.java'),
    ('TransactionTemplate', 'support/TransactionTemplate.class'),
    ('NoTypeOrMemberHasThisName987', None),
]


def symbols(server, samples):
    def search(query, expected):
        t0 = time.perf_counter()
        result = server.tool('search_symbol', q=query, limit=5, include_external=True)
        ms = elapsed(t0)
        assert not result.get('partialResultReason'), result
        items = result['items']
        if expected is None:
            assert not items, items
        else:
            assert any(item['filePath'].endswith(expected) for item in items), (query, items)
        return ms

    cold = {query: round(search(query, expected), 2) for query, expected in JAVA8}
    values = [search(*JAVA8[n % len(JAVA8)]) for n in range(samples)]
    print(json.dumps(dict(samples=samples, rss=server.rss(), firstMs=cold,
                          warmMs=estimate(values),
                          byQuery={q: estimate(values[i::len(JAVA8)]) for i, (q, _) in enumerate(JAVA8)})))


def run(args):
    os.environ['RIVO_MAVEN_REPO'] = str(args.repository.resolve(strict=True))
    auto = 'org.springframework.boot:spring-boot-autoconfigure'
    fqn = 'org.springframework.boot.autoconfigure.jdbc.DataSourceAutoConfiguration'
    with tempfile.TemporaryDirectory() as cache, Server(args.bin, args.root, cache) as server:
        stats = server.tool('index_project')
        assert stats['files'] >= 266 and not stats['syntaxErrors'], stats
        if args.symbols:
            return symbols(server, max(args.samples, len(JAVA8)))
        results = {label: [] for label in ('dependencies', 'registration', 'external')}
        for _ in range(args.samples + 1):
            start = time.perf_counter()
            deps = server.tool('analyze_dependencies', module='ruoyi-admin', library=auto)
            results['dependencies'].append(elapsed(start))
            item = deps['libraries']['items'][0]
            assert item['name'] == auto and item['version'] == '2.5.15' and item['jarAvailable'], item
            start = time.perf_counter()
            report = server.tool('trace_spring_autoconfiguration', className=fqn)
            results['registration'].append(elapsed(start))
            assert report['total'] == 1 and report['items'][0]['decision'] == 'excluded', report
            start = time.perf_counter()
            hit = server.tool('search_symbol', q='DataSourceAutoConfiguration',
                              limit=5, include_external=True)
            results['external'].append(elapsed(start))
            assert any('spring-boot-autoconfigure-2.5.15' in row['filePath'] and
                       'DataSourceAutoConfiguration.' in row['filePath'] for row in hit['items']), hit
        print(json.dumps(dict(samples=args.samples, rss=server.rss(),
                              firstMs={k: round(v[0], 2) for k, v in results.items()},
                              warmMs={k: estimate(v[1:]) for k, v in results.items()})))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root', type=Path)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--bin', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--samples', type=int, default=100)
    parser.add_argument('--symbols', action='store_true',
                        help='Rotate between Java 8 and library queries. Requires JDK 8 sources.')
    run(parser.parse_args())
