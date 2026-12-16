"""Read-only get_symbol_info probes on a Java 8 SDK with sources."""
from pathlib import Path

FILE = Path("src/sample/Standard.java")
SOURCE = """package sample;
import java.util.ArrayList;
import java.util.List;
import java.util.HashMap;
import java.util.Collections;
import java.util.Map;
import java.util.function.Function;
import java.io.Closeable;
import java.io.IOException;
import java.util.stream.Stream;
import java.util.Optional;
import static java.util.Collections.sort;

class Standard {
    List<String> list = new ArrayList<>();
    Object use(String s, List<String> words, int n, Closeable c) throws IOException {
        ArrayList<String> values = new ArrayList<>(words);
        values.add(s);
        words.add(1, s);
        String first = words.get(0);
        int size = values.size();
        boolean ok = words.isEmpty();
        String str = s.substring(n);
        s.substring(0, n);
        char ch = s.charAt(n);
        int at = s.indexOf("foo", n);
        String copy = String.valueOf(n);
        boolean yes = "foo".equals(s);
        int parsed = Integer.parseInt(s);
        String path = System.getProperty(s);
        System.out.println(s);
        Collections.sort(words);
        Collections.reverse(words);
        sort(words);
        Object result = Collections.emptyList();
        Map<String,Integer> counts = new HashMap<>();
        counts.put(s, n);
        counts.get(s);
        counts.getOrDefault(s, 0);
        Map.Entry<String,Integer> entry = null;
        entry.getKey();
        Stream<String> seq = words.stream();
        Function<String,String> trim = String::trim;
        Optional<String> maybe = Optional.ofNullable(s);
        maybe.orElse(s);
        c.close();
        return n > 0 ? str : new Object();
    }
}
"""
PROBES = [
    (2, "ArrayList"), (3, "List"), (4, "HashMap"), (5, "Collections"),
    (6, "Map"), (7, "Function"), (8, "Closeable"), (9, "IOException"),
    (10, "Stream"), (11, "Optional"), (12, "sort"),
    (15, "List"), (15, "String"), (15, "ArrayList"),
    (16, "Object"), (16, "Closeable"), (16, "IOException"),
    (17, "ArrayList"), (17, "new ArrayList", 4),
    (18, "add"), (19, "add"), (20, "get"), (21, "size"), (21, ".size", 1), (22, "isEmpty"),
    (23, "substring"), (24, "substring"), (25, "charAt"), (26, "indexOf"),
    (27, "valueOf"), (28, "equals"), (29, "Integer"), (29, "parseInt"),
    (30, "System"), (30, "getProperty"), (31, "out"), (31, "println"),
    (32, "Collections"), (32, "sort"), (33, "reverse"), (34, "sort"),
    (35, "emptyList"), (36, "HashMap"), (37, "put"), (38, "get"), (39, "getOrDefault"),
    (40, "Map"), (40, "Entry"), (41, "getKey"), (42, "stream"),
    (43, "trim =", 0), (43, "::trim", 2), (44, "ofNullable"), (45, "orElse"),
    (46, "close"), (47, "Object"),
]


def extend(root):
    with (root / FILE).open("x", encoding="utf-8") as source:
        source.write(SOURCE)


def cases(root):
    assert (root / FILE).read_text(encoding="utf-8") == SOURCE
    lines = SOURCE.splitlines()
    for line, anchor, *offset in PROBES:
        column = lines[line - 1].index(anchor) + 1 + (offset[0] if offset else 0)
        yield "get_symbol_info", dict(filePath=str(FILE), line=line, column=column)
