"""Compare navigation ranges and scores with a local IDEA distribution, offline."""
import argparse
import os
from pathlib import Path
import random
import subprocess
import sys
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
TEST = "index::search::matcher::tests::platform_oracle"
PARTS = (
    "Open Option Archive Create Cache Add Set Entry Item Count End Run Multi ABC API META XML "
    "HTTP Url URL File Path Store User Account Call Client LLL ID Foo UTF J8 _ $ _ID _BASE "
    "00 12 100 112 8 11 123 22 23 2 0 9 21 10 20 From1T left start attr from get new "
    "name alpha abc id foo δέ カナ ひら API名 处理 合同 読み 中文 请求 用户 服务 更新"
).split() + list("AaBcDdEfUxXCYWI")
SCRIPTS = (
    "ǅano ǄAB ß ßerver Straße Gerät Geräte Ärzte Treffer ẞ 東京銀行 КлассЮ πμη ᾗ "
    "ΠΜΗ AΣΟΣ База ςσ ριζά ΡΊΖΑ δέ İ ı İd ﬃ ﬀ 𠀀 𠮷田 𝘿ata 𐐨 𐐬 μ ß Ⅷ ⑩点 921 1²A "
    "3ⁱ ٨ ٧试 कंचन कर्ता ᴭ ᵥ Ⓐ のログイン にほん 読み ﾖﾐ 々〆例 変数名 返却 書カナート ∫ 变量 中文 处理 数据 "
    "用户 更新 查询 沈阳 abc xyz Scan Cache Text Long API URL XML Yx YX bar Foo 99 "
    "Get 名Y"
).split()
INSERTS = ("*", "*", " ", "* ", "**", ".*", " ", "1", "aA")


def pairs(seed, count, words=PARTS):
    rng = random.Random(seed)
    for _ in range(count):
        parts = rng.choices(words, k=rng.randint(1, 6))
        if rng.randrange(6) == 0:
            parts.insert(rng.randrange(len(parts)), rng.choice(".-+_$\0:"))
        name = "".join(parts)
        for _ in range(7):
            if rng.randrange(3):
                indices = rng.sample(range(len(name)), rng.randint(1, min(11, len(name))))
                q = "".join(name[i] for i in sorted(indices))
            else:
                a, b = sorted(rng.sample(range(len(name) + 1), 2))
                q = name[a:b]
            q = rng.choice((q, q, q, q.upper(), q.lower(), q.swapcase()))
            if rng.randrange(3) == 0:
                index = rng.randrange(len(q) + 1)
                q = q[:index] + rng.choice(INSERTS) + q[index:]
            yield ("*" if rng.randrange(3) else "") + q, name


def check(idea, seed, count, corpus):
    # Keep this script directly runnable from a checkout.
    sys.path.insert(0, str(HERE.parent))
    from navigation.reference.native import adapter

    with TemporaryDirectory(prefix="rivo-matcher-") as scratch:
        tmp = Path(scratch)
        requests = tmp / "pairs.tsv"
        results = tmp / "reference.tsv"
        with requests.open("w", encoding="utf-8") as stream:
            for query, name in pairs(seed, count, corpus):
                stream.write(f"{query}\t{name}\n")
        with requests.open("rb") as source, results.open("wb") as out:
            subprocess.run([adapter(), idea, "NameMatches"],
                           stdin=source, stdout=out, timeout=120, check=True)
        with results.open("rb") as stream:
            if sum(1 for _ in stream) != count * 7:
                raise RuntimeError("Unexpected reference response count")
        run = subprocess.run(
            ["cargo", "test", "--locked", "-p", "rivo-java", "--lib", TEST, "--",
             "--exact", "--nocapture"],
            env=dict(os.environ, RIVO_TEST_NAME_MATCHES=str(results)),
            cwd=REPO, text=True, encoding="utf-8", stdout=subprocess.PIPE, timeout=600,
        )
        print(run.stdout, end="")
        run.check_returncode()
        if f"Verified {count * 7} matcher results" not in run.stdout:
            raise RuntimeError("The differential test did not run")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("idea", type=Path, help="IDEA installation with lib and jbr directories")
    parser.add_argument("--seed", type=int, default=8311190)
    parser.add_argument("--corpus", choices=["names", "scripts"], default="names")
    parser.add_argument("--names", type=int, default=15000)
    args = parser.parse_args()
    if not 1 <= args.names <= 100000:
        parser.error("--names must be in 1..100000")
    check(args.idea.resolve(strict=True), args.seed, args.names,
          PARTS if args.corpus == "names" else SCRIPTS)
