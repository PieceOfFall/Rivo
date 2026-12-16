"""Small synchronous MCP client. Time the full request and response, not a Rust helper."""
import json
import os
from pathlib import Path
import select
import subprocess
import time


def elapsed(start):
    return (time.perf_counter() - start) * 1000


class Server:
    def __init__(self, binary, root, cache, *, strict=False):
        self.sequence = 0
        start = time.perf_counter()
        self.process = subprocess.Popen(
            [binary, '--root', root, *([] if strict else ['--enhanced']), 'mcp'],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            env={**os.environ, 'RIVO_CACHE_DIR': str(cache)})
        try:
            self.call('initialize', {
                'protocolVersion': '2025-11-25',
                'capabilities': {},
                'clientInfo': {'name': 'rivo-bench', 'version': '1'},
            })
            self.send({'method': 'notifications/initialized'})
            self.startup_ms = elapsed(start)
        except BaseException:
            self.close()
            raise

    def send(self, message):
        line = json.dumps({'jsonrpc': '2.0', **message}) + '\n'
        self.process.stdin.write(line.encode())
        self.process.stdin.flush()

    def call(self, method, params):
        self.sequence += 1
        self.send({'id': self.sequence, 'method': method, 'params': params})
        while True:
            if not select.select([self.process.stdout], [], [], 180)[0]:
                raise TimeoutError(method)
            data = self.process.stdout.readline()
            if not data:
                raise RuntimeError('MCP server stopped')
            msg = json.loads(data)
            if msg.get('id') == self.sequence:
                if 'error' in msg:
                    raise RuntimeError(msg['error'])
                return msg['result']

    def tool(self, name, **args):
        answer = self.call('tools/call', {'name': name, 'arguments': args})
        if answer.get('isError'):
            raise ValueError(answer['content'][0]['text'])
        return answer.get('structuredContent') or json.loads(answer['content'][0]['text'])

    def rss(self):
        fields = Path('/proc', str(self.process.pid), 'status').read_text().splitlines()
        return {k: int(line.split()[1]) * 1024 for k in ('VmRSS', 'VmHWM')
                for line in fields if line.startswith(k + ':')}

    def close(self):
        self.process.stdin.close()
        try:
            self.process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        self.process.stdout.close()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()
