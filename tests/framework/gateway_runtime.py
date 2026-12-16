"""Compare local Rivo traces against the actual reactive Spring Cloud Gateway filters."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

from tests.support.cli import read_only as call


GATEWAY = {
    "spring-cloud-gateway-server-3.1.10.jar": "a752d4f41ea2c04a91827057156c9740a168d06ca316c200b0ba2d024e5745fa",
    "spring-test-5.3.39.jar": "c17d9ef8ef35b1de62f9fd22078fb7b027a0e1a2c33c03260ebebe675b136e53",
    "spring-webflux-5.3.39.jar": "158194bb4fc134069500a16e0617407e2f62015c78c4400d0b7f784a0d2323c5",
    "reactor-core-3.4.41.jar": "27ffc421736b78481e815c407acc8a169a417d2bea6ed79bf56eb2a32d80ade8",
    "reactive-streams-1.0.4.jar": "f75ca597789b3dac58f61857b9ac2e1034a68fa672db35055a8fb4509e325f28",
}

FILTERS = {
    "strip": ["StripPrefix=1", "PrefixPath=/backend/rest"],
    "set": ["SetPath=/items/{id}"],
    "rewrite": [r"RewritePath=/public/(?<code>[0-9]+), /items/$\{code}"],
}


def run(args, root):
    home = Path(os.environ["JAVA_HOME"])
    jars = []
    for name, digest in GATEWAY.items():
        path = (args.gateway / name).resolve(strict=True)
        assert hashlib.sha256(path.read_bytes()).hexdigest() == digest, name
        jars.append(path)
    for lib in ["web", "core", "context", "jcl", "beans", "expression", "aop"]:
        name = f"spring-{lib}"
        jars.append(args.repository / f"org/springframework/{name}/5.3.39/{name}-5.3.39.jar")
    jars.append(args.repository / "org/springframework/boot/spring-boot/2.5.15/spring-boot-2.5.15.jar")
    jars.append(args.repository / "jakarta/validation/jakarta.validation-api/2.0.2/jakarta.validation-api-2.0.2.jar")
    cp = os.pathsep.join(str(p.resolve(strict=True)) for p in [root, *jars])
    probe = Path(__file__).parents[1] / "fixtures/gateway/GatewayProbe.java"
    javac = home / "bin/javac"
    target = [] if (home / "jre/lib/rt.jar").exists() else ["--release", "8"]
    order = probe.with_name("DefaultOrderProbe.java")
    subprocess.run([javac, *target, "-proc:none", "-cp", cp, "-d", root, probe, order], check=True, timeout=60)
    assert int.from_bytes((root / "GatewayProbe.class").read_bytes()[6:8], "big") == 52
    sample = root / "example"
    sample.mkdir()
    config = sample / "application.yml"
    config.write_text("""spring.cloud.gateway:
  default-filters:
    - PrefixPath=/front
    - PrefixPath=/global
  routes:
    - id: mixed
      uri: lb://inventory
      predicates:
        - Path=/public/**
      filters:
        - StripPrefix=1
        - PrefixPath=/local
""")
    path = "/public/item/42"
    actual = subprocess.run([home / "bin/java", "-cp", cp, "DefaultOrderProbe"], timeout=30,
                            check=True, capture_output=True, text=True).stdout.splitlines()
    trace = call(args.binary.resolve(strict=True), sample, "trace_gateway_route", path=path, httpMethod="GET")
    observed = []
    for step in trace["items"][0]["filters"]:
        path = step.get("path", path)
        observed.append(path)
    assert len(observed) == 4 and observed == actual, (observed, actual)
    print(home.name, "ordered filter paths", observed, flush=True)
    count = 1
    for operation, filters in FILTERS.items():
        text = """spring.cloud.gateway.routes:
  - id: probe
    uri: lb://local
    predicates:
      - Path=/public/{id},/api/**
      - Method=GET,HEAD
    filters:
"""
        config.write_text(text + "".join(f"      - '{row}'\n" for row in filters))
        paths = ["/public/42", "/public/32/", "/public/other", "/missing"]
        if operation == "strip":
            paths += ["/api", "/api/", "/api/a//b/", "/api/orders/47"]
        for path, method in [(p, "GET") for p in paths] + [("/public/80", "HEAD"), ("/public/9", "POST")]:
            answer = subprocess.run([home / "bin/java", "-cp", cp, "GatewayProbe",
                                     path, method, operation], timeout=30, check=True,
                                    capture_output=True, text=True).stdout.strip()
            response = call(args.binary.resolve(strict=True), sample, "trace_gateway_route",
                            path=path, httpMethod=method)
            assert response["total"] == int(answer != "NO_MATCH"), (path, method, response, answer)
            if response["total"]:
                route = response["items"][0]
                assert route["status"] == "match" and route["rewrittenPath"] == answer, (path, route, answer)
            count += 1
        print(home.name, operation, count, "cumulative requests matched", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/release/rivo"))
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--gateway", type=Path, required=True)
    with tempfile.TemporaryDirectory() as tmp:
        run(parser.parse_args(), Path(tmp))
