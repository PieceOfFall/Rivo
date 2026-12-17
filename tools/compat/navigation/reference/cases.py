"""The order matters for probes that deliberately revisit a warm name index."""

import lineage


def cases():
    probes = {}

    def add(label, name, args):
        if label in probes:
            raise ValueError(f"Duplicate probe {label}")
        probes[label] = (name, args)

    def search(label, q, **options):
        add(label, "search_symbol", dict(q=q, **options))

    def call(label, target, *, incoming=False, depth=1, **options):
        kind = "INCOMING_CALLS" if incoming else "OUTGOING_CALLS"
        add(
            label,
            "analyze_calls",
            dict(symbolFqn=target, analysisKind=kind, depth=depth, timeout=90000, **options),
        )

    search("sdk", "java.lang.Object", include_external=True, limit=5)
    search("blank", "  \t")
    search("negative", "Single", limit=-1)
    search("bad-exclude", "Single", paths=["! "])
    search("outside", "Single", paths=["../escape/*"])
    for limit in [1, 2, 5001]:
        search(f"limit-{limit}", "link.Single", limit=limit)
    search("scope", "Single", paths=["./src/link/"])
    search("exclude", "Single", paths=["!src/link/"])
    search("basename", "Single", paths=["Runner.java"])
    search("directory", "Single", paths=["src/link"])
    search("spaced", " link.Single ")
    for i in range(5):
        search(f"direct-{i}", f"VectorPlane{i}Zip")
        search(f"collision-{i}", f"VectorPlane{i}*Z")
    search("collision-all", "VectorPlane*Z")
    search("collision-two", "VectorPlane*Zi")
    for n in [98, 99, 100, 101]:
        for label, tail in [("plain", "B"), ("star", "*B"), ("space", " B")]:
            search(f"{label}-{n}", "x" * n + tail)
    for label, q in [
        ("local", "LumenWorker"),
        ("workers", "linkWorker"),
        ("visit", "visitWidget"),
        ("inner", "WidgetManager$Emitter"),
        ("nested", "LumenWorker.linkWorker"),
        ("outer", "outerAnchor"),
        ("start", "startWidget"),
        ("enum", "enumOnlyMarker"),
        ("class", "WeaveCandidate"),
        ("method", "weaveReceipt"),
        ("field", "weaveAnswer"),
        ("members", "WeaveCandidate.weave*"),
        ("signature", "app.local.WeaveCandidate.weaveReceipt(int)"),
        ("full", "app.local.WeaveCandidate.weaveReceipt"),
        ("star-prefix", "*WeaveCandidate"),
    ]:
        search(label, q, include_external=True, limit=35)
    search("project", "WeaveCandidate")
    search("only-project", "weaveReceipt", include_external=True, paths=["src/app/**"])
    search("exclude-project", "weaveReceipt", include_external=True, paths=["!src/**"])
    for label, query in [
        ("type", "link.Parent"),
        ("type-args", "link.Parent(String)"),
        ("suffix", "link.Single(String)"),
        ("ctor", "link.Single.Single(String)"),
        ("sub", "link.Sub.Sub(String)"),
        ("sub-qualified", "link.Sub.Sub(java.lang.String)"),
        ("sub-hash", "link.Sub#Sub(String)"),
        ("sub-default", "link.Sub.Sub()"),
        ("sub-int", "link.Sub.Sub(int)"),
        ("implicit", "link.Child.Child(int)"),
        ("empty", "   "),
        ("not-found", "never.made.Auxtsyg"),
        ("process", "arity.Endpoint.run"),
        ("seven", "arity.Endpoint.seven"),
        ("eight", "arity.Endpoint.eight"),
        ("nine", "arity.Endpoint.nine"),
        ("overloads", "arity.Endpoint.send"),
        ("long", "arity.Endpoint.send(int,int,int,int,int,int,int,long)"),
        ("locals", "LumenWorker.linkWorker"),
        ("all-workers", "linkWorker"),
        ("all-visits", "visitWidget"),
        ("outer-tree", "nesting.WidgetManager.outerAnchor"),
        ("emitter", "nesting.WidgetManager$Emitter.linkWorker"),
        ("worker-enum", "enumOnlyMarker"),
        ("worker-body", "startWidget"),
        ("short", "weaveReceipt"),
        ("qualified", "app.local.WeaveCandidate.weaveReceipt(int)"),
        ("hash", "app.local.WeaveCandidate#weaveReceipt(int)"),
        ("fallback", "app.local.WeaveCandidate.weaveReceipt(foobar)"),
        ("package", "app.local.WeaveCandidate.weaveReceipt"),
        ("js", "start.start(stage)"),
    ]:
        call(label, query)
    for method in ["onlyNew", "onlyCall", "both", "reverse", "many", "different"]:
        call(method, "actions.Users." + method, depth=2)
    call("implicit-memo", "actions.Memos.run", depth=2)
    call("merge", "actions.Fetch.Fetch()")
    call("usage", "nesting.WidgetManager.startWidget", incoming=True)
    call("overload-usage", "arity.Endpoint.eight", incoming=True)
    call("root", "link.Runner.build", depth=0)
    call("tree", "link.Runner.build", depth=4)
    call("paged", "link.Runner.build", depth=4, maxChildren=1)
    call("offset", "link.Runner.build", depth=4, maxChildren=1, childOffset=1)
    call("cut", "link.Runner.build", depth=4, maxNodes=2)
    call("branch", "link.Runner.build", depth=2, treePath=["link.Sub()"])
    call("past", "link.Runner.build", depth=2, treePath=["Missing()"])
    call("depth", "link.Runner.build", depth=-1)
    call("nodes", "link.Runner.build", maxNodes=0)
    call("children", "link.Runner.build", maxChildren=0)
    call("negative-offset", "link.Runner.build", childOffset=-1)
    for direction, query, _ in lineage.PROBES:
        call(lineage.label(direction, query), "lineage." + query, incoming=direction == "in")
    return probes


def owner_cases():
    """One bounded scan of each top-level compiled class in the Java 8 SDK."""
    requests = {}
    for target in (
        "java.util.Formatter.DateTime()",
        "java.lang.String.String(String)",
        "java.util.HashMap.TreeNode()",
        "java.util.ArrayList.Itr()",
        "java.lang.Thread.State()",
        "java.util.regex.Pattern.Node()",
        "java.util.Collections.EmptyIterator()",
        "java.nio.charset.StandardCharsets.UTF_8()",
        "java.util.Map.Entry()",
        "java.lang.Runnable.run()",
        "java.io.Closeable.close()",
        "java.lang.Enum.valueOf()",
        "java.util.concurrent.ConcurrentHashMap.Node()",
        "java.util.concurrent.CompletableFuture.Result()",
        "java.awt.Component.requestFocus()",
        "java.awt.Container.validate()",
        "java.lang.Class.getMethods()",
        "java.time.LocalDate.of()",
        "java.util.Arrays.asList()",
        "java.util.regex.Matcher.group()",
        "java.io.ObjectStreamClass.lookup()",
        "java.util.TreeMap.Entry()",
        "java.math.BigDecimal.add()",
        "java.util.Locale.Category()",
        "java.lang.annotation.Retention.value()",
        "java.util.function.Function.apply()",
        "java.util.Optional.of()",
        "java.util.zip.ZipFile.entries()",
        "java.net.URI.toString()",
        "java.lang.reflect.Method.invoke()",
        "java.util.concurrent.TimeUnit.toMillis()",
        "java.util.stream.Stream.map()",
    ):
        owner = target.split("(", 1)[0].rsplit(".", 1)[0]
        requests[owner] = (
            "analyze_calls",
            dict(symbolFqn=target, analysisKind="OUTGOING_CALLS", depth=0, timeout=95000),
        )
    return requests
