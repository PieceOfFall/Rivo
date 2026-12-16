"""Time complete search_symbol responses, including scoped override selection."""
import argparse
import json
from pathlib import Path
import tempfile
import time

from roundtrip import estimate
from stdio import Server, elapsed

# Each query must find its target within the first 50 rows.
SAMPLES = {
    'ruoyi': (
        ('SysUserController', 'SysUserController'),
        ('ISysUserService', 'ISysUserService'),
        ('SysUserServiceImpl', 'SysUserServiceImpl'),
        ('SysUserMapper', 'SysUserMapper'),
        ('ISysUserService.selectUserList', 'ISysUserService'),
        ('selectUserList', 'ISysUserService'),
        ('SysUserController.list', 'SysUserController'),
        ('updateUserStatus', 'ISysUserService'),
        ('insertUserAuth', 'ISysUserService'),
        ('selectUserById', 'ISysUserService'),
        ('SUC', 'SysUserController'),
        ('SUSI', 'SysUserServiceImpl'),
        ('ISUS.sUL', 'ISysUserService'),
        ('Sys*ServiceImpl', 'SysUserServiceImpl'),
        ('SysUserM.sUBI', 'SysUserMapper'),
    ),
    'spring': (
        ('BeanFactory', 'BeanFactory'),
        ('RequestMapping', 'RequestMapping'),
        ('DispatcherServlet', 'DispatcherServlet'),
        ('JdbcTemplate', 'JdbcTemplate'),
        ('AnnotationConfigApplicationContext', 'AnnotationConfigApplicationContext'),
        ('BeanFactory.getBean', 'BeanFactory'),
        ('JdbcTemplate.queryForObject', 'JdbcTemplate'),
        ('DispatcherServlet.doDispatch', 'DispatcherServlet'),
        ('AbstractApplicationContext.refresh', 'AbstractApplicationContext'),
        ('RequestMappingHandlerMapping', 'RequestMappingHandlerMapping'),
        ('ACAC', 'AnnotationConfigApplicationContext'),
        ('RMHM', 'RequestMappingHandlerMapping'),
        ('JdbcT.qFO', 'JdbcTemplate'),
        ('Anno*App*Context', 'AnnotationConfigApplicationContext'),
        ('DispS.doD', 'DispatcherServlet'),
    ),
}


def run(args):
    cases = SAMPLES[args.project]
    if args.literal:
        cases = cases[:10]
    data = {q: [] for q, _ in cases}
    cache = args.cache
    with Server(args.bin, args.root, cache, strict=True) as server:
        for _ in range(args.rounds + 1):
            for q, stem in cases:
                start = time.perf_counter()
                result = server.tool('search_symbol', q=q, limit=50)
                data[q].append(elapsed(start))
                assert not result.get('partialResultReason'), (q, result.get('partialResultReason'))
                files = [Path(item['filePath']).stem for item in result['items']]
                assert stem in files, (q, stem, files[:12])
        warm = [x for times in data.values() for x in times[1:]]
        warm_stats = estimate(warm)
        print(json.dumps(dict(samples=len(warm), firstMs=round(data[cases[0][0]][0], 2),
                              warmMs=warm_stats, rss=server.rss(),
                              byQuery={q: estimate(times[1:]) for q, times in data.items()})))
        if args.max_p95_ms is not None and warm_stats['p95'] > args.max_p95_ms:
            raise SystemExit(f"Warm P95 exceeds {args.max_p95_ms} ms")


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('project', choices=SAMPLES)
    parser.add_argument('root', type=Path)
    parser.add_argument('--bin', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('--cache', type=Path)
    parser.add_argument('--rounds', type=int, default=10)
    parser.add_argument('--max-p95-ms', type=float, help='Fail if the warm P95 exceeds this bound')
    parser.add_argument('--literal', action='store_true', help='Run only the ten literal searches')
    with tempfile.TemporaryDirectory() as path:
        options = parser.parse_args()
        if options.rounds < 1:
            parser.error('rounds must be positive')
        options.cache = options.cache or Path(path)
        run(options)
