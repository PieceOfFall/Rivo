"""Exercise the public replay checker without an IDE or a live project."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CHECK = Path(__file__).resolve().parents[2] / 'tools/compat/check_calls.py'


def answer(*options):
    body = "Ambiguous symbolFqn `run`. Pass one exact signature as `symbolFqn`:"
    for owner, parameter in options:
        body += (f'\n- run(int {parameter}): void of class {owner} (run(int))'
                 f'\n  symbolFqn: {owner}.run(int)')
    return dict(error=True, value=body)


class CallComparison(unittest.TestCase):
    def run_case(self, expected, actual, *args):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            requests = [['analyze_calls', {'symbolFqn': 'run'}] for _ in expected]
            ref = dict(requests=requests, results=expected)
            (root / 'idea.json').write_text(json.dumps(ref), encoding='utf-8')
            (root / 'rivo.json').write_text(json.dumps(actual), encoding='utf-8')
            return subprocess.run([sys.executable, CHECK, root, *args],
                                  text=True, capture_output=True)

    def test_options_are_whole_blocks_with_multiplicity(self):
        a, b, c = ('A', 'id'), ('B', 'id'), ('B', 'count')
        ref = answer(a, b, b)
        got = self.run_case([ref] * 4, [ref, answer(b, a, b), answer(a, b, c), answer(a, b)],
                            '--require', 'same-candidates')
        self.assertEqual(got.returncode, 1)
        self.assertEqual(json.loads(got.stdout), dict(exact=1, candidate_order=1,
                                                       candidate_metadata=1, candidate_set=1))
        ok = self.run_case([ref], [answer(b, a, b)], '--require', 'same-candidates')
        self.assertEqual(ok.returncode, 0, ok.stderr)
        strict = self.run_case([ref], [answer(b, a, b)], '--require', 'exact')
        self.assertEqual(strict.returncode, 1)

    def test_errors_and_success_trees_are_compared_separately(self):
        item = dict(error=False, value='root')
        other = dict(error=False, value='other')
        bad = dict(error=True, value='unknown')
        got = self.run_case([item, item, item, bad],
                            [other, bad, {'failure': 'timeout'}, dict(error=True, value='missing')])
        self.assertEqual(got.returncode, 0, got.stderr)
        self.assertEqual(json.loads(got.stdout), dict(tree=1, status=1, client=1, error_text=1))
        self.assertNotEqual(self.run_case([item], []).returncode, 0)
        self.assertNotEqual(self.run_case([], []).returncode, 0)


if __name__ == '__main__':
    unittest.main()
