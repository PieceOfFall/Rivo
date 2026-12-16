"""Time validated Java 8 source, SDK and binary call hierarchy requests over MCP stdio."""
import argparse
import hashlib
import json
import sys
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from roundtrip import estimate
from stdio import Server, elapsed

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools/compat"))
from calls import constructors, sdk_pages
import sample


def queries():
    def case(symbol, depth, *tokens, incoming=False, **params):
        kind = "INCOMING_CALLS" if incoming else "OUTGOING_CALLS"
        return dict(symbolFqn=symbol, analysisKind=kind, depth=depth, **params), tokens

    yield case("sample.LibraryUse.use", 2, "fixture.Store.Channel()", "fixture.Store.Sender()",
               "fixture.Store.Sender.send()", "fixture.Store.read(int)", "java.lang.Exception()")
    yield case("sample.Pipeline.batch", 1, "sample.Handler.apply(String)", "sample.Pipeline.clean(String)",
               "java.util.stream.Stream.map(", "java.util.Collection.stream()")
    yield case("sample.Pipeline.process", 2, "sample.Second.apply(String)", "sample.First.apply(String)",
               "sample.Pipeline.clean(int)", "sample.Pipeline.clean(String)")
    yield case("sample.Pipeline.caller", 1, "fixture.Store.Reader.read(int)", "fixture.Store.read(int)",
               "sample.Pipeline.process(String)", treePath=["sample.Pipeline.run(Store, String)"])
    yield case("sample.Pipeline.recurse", 3, "sample.Pipeline.recurse(int)", "sample.Pipeline.process(String)")
    yield case("fixture.Store.read(int)", 1, "sample.Pipeline.run(Store, String)",
               "sample.LibraryUse.use(Store, Session<Failure>)", incoming=True)
    yield case("ct.Holder.run", 3, "ct.Many(String)", "ct.Many(int)", "ct.Root()", "ct.Nested.Inner()")
    yield case("fixture.Store.Failure.Failure()", 3, "java.lang.Exception()", "java.lang.Throwable()",
               "java.lang.Object()")
    yield case("sample.Standard.use", 1, "java.lang.String.substring(int, int)", "java.util.Map.Entry.getKey()",
               "java.util.ArrayList.add(E)")


def sdk_queries():
    """Ask for runtime callers, specializations, then path and page continuations."""
    def probe(symbol, *expected, incoming=False, depth=1, **kwargs):
        kind = "INCOMING_CALLS" if incoming else "OUTGOING_CALLS"
        return dict(symbolFqn=symbol, analysisKind=kind, depth=depth, timeout=60000, **kwargs), expected

    stream = "java.util.Collection.stream"
    api = "java.util.stream.Stream.map(Function<? super T, ? extends R>)"
    target = "java.util.stream.ReferencePipeline.map(Function<? super P_OUT, ? extends R>)"
    yield probe("sample.Pipeline.batch", api, target, "sample.Handler.apply(String)", depth=2)
    yield probe("java.util.Optional.orElse", "sample.Standard.use(", "!/", incoming=True, maxChildren=1000)
    yield probe(stream, "sample.Pipeline.batch(", "sample.Standard.use(", incoming=True, maxChildren=1000)
    yield probe("java.lang.String.trim", "usages", "childOffset=50", incoming=True)
    yield probe("sample.Pipeline.batch", target, depth=0, treePath=[api, target])
    yield probe(stream, "childOffset=1", maxChildren=1)
    yield probe(stream, "childOffset=2", maxChildren=1, childOffset=1)


def sdk_page_queries(root):
    """Time the first page for each large SDK search, including attachment binding."""
    expected = ('src.zip!/', 'treePath=["')
    yield dict(symbolFqn="java.util.Optional.orElse", analysisKind="INCOMING_CALLS",
               depth=1, timeout=60000, maxChildren=500), expected
    for name, params in sdk_pages.cases(root):
        if name == "analyze_calls" and params["childOffset"] == 0:
            yield params, expected


def project_queries(corpus):
    def case(symbol, *tokens, incoming=False):
        kind = "INCOMING_CALLS" if incoming else "OUTGOING_CALLS"
        return dict(symbolFqn=symbol, analysisKind=kind, depth=1, timeout=60000), tokens

    if corpus == "ruoyi":
        service = "com.ruoyi.system.service.impl.SysUserServiceImpl"
        mapper = "com.ruoyi.system.mapper.SysUserMapper"
        api = "com.ruoyi.system.service.ISysUserService"
        yield case(service + ".selectUserById", mapper + ".selectUserById(Long)")
        yield case(mapper + ".selectUserById", service + ".selectUserById(Long)", incoming=True)
        yield case("com.ruoyi.web.controller.system.SysUserController.list", api + ".selectUserList(SysUser)")
        yield case(api + ".selectUserList", "SysUserController.list(SysUser)", incoming=True)
    else:
        context = "org.springframework.context.support.AbstractApplicationContext"
        factory = "org.springframework.beans.factory.support.AbstractBeanFactory"
        yield case(context + ".obtainFreshBeanFactory", context + ".refreshBeanFactory()")
        yield case(context + ".prepareRefresh", context + ".refresh()", incoming=True)
        yield case(context + ".refresh", context + ".prepareRefresh()", context + ".obtainFreshBeanFactory()")
        yield case(factory + ".getBean(String)", factory + ".doGetBean(")


def run(args, tmp):
    if args.corpus:
        root = args.project.resolve(strict=True)
        probes = list(project_queries(args.corpus))
    elif args.sdk_pages:
        root = tmp / "fixture"
        sdk_pages.extend(root)
        probes = list(sdk_page_queries(root))
    else:
        root = tmp / "fixture"
        sample.create(root)
        constructors.extend(root)
        probes = list(sdk_queries() if args.sdk else queries())
    name = "get_call_hierarchy" if args.enhanced else "analyze_calls"
    digests = {}
    with Server(args.bin, root, tmp / "cache", strict=not args.enhanced) as server:
        def measure(index, connection=server):
            params, expected = probes[index]
            start = time.perf_counter()
            reply = connection.call("tools/call", dict(name=name, arguments=params))
            duration = elapsed(start)
            text = reply["content"][0]["text"]
            if reply.get("isError") or any(key not in text for key in expected):
                raise RuntimeError(f"Invalid hierarchy for {params!r}, expected {expected!r}\n{text[:2000]}")
            # Snapshot the complete response outside the timed interval so a
            # faster implementation can also be checked against a baseline.
            digest = hashlib.sha256(text.encode("utf-8")).hexdigest()
            if digests.setdefault(index, digest) != digest:
                raise RuntimeError(f"Hierarchy changed between runs for {params!r}")
            if index == 0 and not (args.corpus or args.sdk or args.sdk_pages):
                if args.enhanced:
                    tree = reply.get("structuredContent") or json.loads(text)
                    counts = {node["symbol"]: node["usages"] for node in tree["children"]}
                    valid = counts.get("fixture.Store.read(int)") == 3 and counts.get("fixture.Store.Sender.send()") == 2
                else:
                    valid = "read(int) [3 usages" in text and "send() [2 usages" in text
                if not valid:
                    raise RuntimeError("Incorrect counts for method references or inherited calls")
            return duration

        first = measure(0)
        warmup = [measure(i) for i in range(len(probes))]
        readings = [measure(i) for _ in range(args.rounds) for i in range(len(probes))]
        stats = estimate(readings)
        per_query = [dict(query=params["symbolFqn"], kind=params["analysisKind"], sha256=digests[i],
                          **estimate(readings[i::len(probes)]))
                     for i, (params, _) in enumerate(probes)]
        result = dict(tool=name, firstMs=round(first, 3), warmup=estimate(warmup),
                      samples=len(readings), rotating=stats, rss=server.rss(), queries=per_query)
    if args.sdk or args.sdk_pages:
        cache = tmp / "cache" / "sdk-calls-v1"
        result["sdkCacheBytes"] = sum(file.stat().st_size for file in cache.iterdir())
        sources = tmp / "cache" / "sdk-source-calls-v1"
        result["sdkSourceCacheBytes"] = sum(file.stat().st_size for file in sources.glob("*"))
        with Server(args.bin, root, tmp / "cache", strict=True) as restarted:
            for index, item in enumerate(per_query):
                item["firstMs"] = round(first if index == 0 else warmup[index], 3)
                item["restartMs"] = round(measure(index, restarted), 3)
            result["restartMs"] = per_query[0]["restartMs"]
            result["restartRss"] = restarted.rss()
    print(json.dumps(result), flush=True)
    if args.max_p95_ms and stats["p95"] > args.max_p95_ms:
        raise SystemExit("Call hierarchy exceeded the requested P95")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--rounds", type=int, default=20)
    parser.add_argument("--corpus", choices=["ruoyi", "spring"])
    parser.add_argument("--project", type=Path)
    parser.add_argument("--enhanced", action="store_true")
    sdk = parser.add_mutually_exclusive_group()
    sdk.add_argument("--sdk", action="store_true", help="Include SDK internals and restart against the same cache")
    sdk.add_argument("--sdk-pages", action="store_true", help="Compare large SDK searches before and after restart")
    parser.add_argument("--max-p95-ms", type=float)
    options = parser.parse_args()
    if bool(options.corpus) != bool(options.project):
        parser.error("--corpus and --project must be supplied together")
    if (options.sdk or options.sdk_pages) and (options.corpus or options.enhanced):
        parser.error("--sdk and --sdk-pages require a strict mode sample")
    if options.rounds < 1:
        parser.error("--rounds must be positive")
    with TemporaryDirectory(prefix="rivo-bench-calls-") as base:
        run(options, Path(base))
