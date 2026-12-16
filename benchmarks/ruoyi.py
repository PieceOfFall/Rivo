"""Time cross-module navigation on the pinned Spring Boot 2 RuoYi sample."""
import argparse
import json
from pathlib import Path
import re
import tempfile
import time

from roundtrip import estimate
from stdio import Server, elapsed

SOURCE = 'ruoyi-admin/src/main/java/com/ruoyi/web/controller/system/SysUserController.java'
SERVICE = 'ruoyi-system/src/main/java/com/ruoyi/system/service/ISysUserService.java'
FQN = 'com.ruoyi.system.service.ISysUserService.'


def run(args):
    sites = []
    for line, text in enumerate((args.root / SOURCE).read_text().splitlines(), 1):
        for match in re.finditer(r'\buserService\.(\w+)\(', text):
            column = len(text[:match.start(1)].encode('utf-16-le')) // 2 + 1
            sites.append((match.group(1), line, column))
    assert len(sites) >= 20
    with tempfile.TemporaryDirectory() as cache, Server(args.bin, args.root, cache) as server:
        meta = server.tool('index_project')
        assert meta['files'] >= 266 and not meta['syntaxErrors'], meta
        queries, jumps, refs = [], [], []
        for i in range(args.samples):
            name, line, col = sites[i % len(sites)]
            start = time.perf_counter()
            result = server.tool('search_symbol', q=name, limit=40)
            queries.append(elapsed(start))
            assert any(x['filePath'] == SERVICE for x in result['items']), (name, result)
            start = time.perf_counter()
            result = server.tool('get_symbol_info', filePath=SOURCE, line=line, column=col)
            jumps.append(elapsed(start))
            assert result['symbolInfo']['declarationFile'] == SERVICE, (line, result)
            start = time.perf_counter()
            result = server.tool('find_usages', symbolFqn=FQN + name)
            refs.append(elapsed(start))
            assert any(x['filePath'] == SOURCE and x['startLine'] == line
                       and x['startColumn'] == col for x in result['items']), (line, result)
        print(json.dumps(dict(files=meta['files'], samples=args.samples, sites=len(sites),
                              methods=len({s[0] for s in sites}), searchMs=estimate(queries),
                              jumpMs=estimate(jumps), usagesMs=estimate(refs), rss=server.rss())))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bin', type=Path, default=Path('target/release/rivo'))
    parser.add_argument('root', type=Path)
    parser.add_argument('--samples', type=int, default=100)
    run(parser.parse_args())
