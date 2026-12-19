# Java SE release metadata

The Rust checker needs to know which public API signatures were available to Java 8 users. This index also works with a JDK 8 runtime alone. It contains names, erased member descriptors, generic signatures, declared exceptions, varargs flags, minimum release numbers and release-specific reference supertypes. It contains no class files, executable methods, source text, documentation or constant values.

## Rebuilding

Use a local OpenJDK 25 installation with historical signatures from release 8 through 25. From the repository root run

```sh
cargo run --locked -p rivo-classpath --features sdk-index-builder --example platform_index -- \
  "$JDK25_HOME/lib/ct.sym" target/java-se.zip
cmp target/java-se.zip crates/java-se/data/java-se-8-25.zip
unzip -p target/java-se.zip | grep '^ofVirtual '
```

The checked-in table was derived from [Eclipse Temurin](https://adoptium.net/) OpenJDK 25.0.5.1 on Linux x86_64. Use the same archive and lockfile for a byte comparison. SDK updates may change the facts.

| File | SHA-256 |
|---|---|
| lib/ct.sym | 9cd195ce99c96c3e0e9f22df37906a6a56bce37030574bb4ce00d3c399d942c0 |
| java-se-8-25.zip | bb1cde1e51cfcab6ce2eaa066e294f7ed45d62b0b5dce5810e4af568a3bdd5ce |

## Format and scope

The [generator](../../classpath/examples/platform_index/main.rs) reads stable java and javax signatures, discards preview-only versions at class and member level, and finds public inherited methods across paths present in the same release. It keeps the first known appearance in the 8–25 interval. An 8 means available by that release. Some older types may disappear later. Removal checks, access control, preview flags, backports and third-party extension methods require separate analysis.

Each of 64 deflated text entries contains blank-line-separated groups. The first byte of the BLAKE3 hash of a fully qualified type name modulo 64 selects its group file. The header gives the type name and release, followed by member name, release and erased descriptor, separated by spaces. An asterisk denotes a variable-arity method. A dash denotes a field. A group's inherited signatures are restricted to method names with local declarations or releases added during the type's lifetime. Declaration-specific generic type arguments are erased.

The separate `hierarchy.txt` entry encodes public ancestor reachability for 4,486 types. Each row starts with a qualified type name, its public availability mask and an incomplete-ancestry mask. Each remaining word pairs an ancestor's zero-based row number with the mask of releases where that relation holds. Masks are hexadecimal, with bit N set for release N. The graph follows package-private intermediate types when the input exposes them. Incomplete paths, unknown types and relationships that depend on an unspecified release provide no negative evidence. The 64 member shards and this hierarchy are byte-identical to the earlier 523,102-byte archive.

The additional 64 entries under `types/` use the same class hash. Each class block stores release masks for its class or interface declaration and 38,372 distinct public method records. Of these, 4,246 are constructors and 5,464 have declared exceptions. An M row stores the static, abstract and varargs bits, the method name, and a JVM Signature attribute or descriptor. The 2,771 P rows store protected methods in the same format. Only super signature lookup reads them. Public method enumeration, field lookup and the public exception prefilter exclude these rows. C and I rows hold the class signature or direct parents. An F row stores the static bit, field name and generic signature or erased descriptor. The 6,613 public field names on public classes include 6,400 static fields. Two fields in the Image I/O API have a raw array type on Java 8 and a generic array type from Java 9 onwards. Separate release masks preserve these differences in 6,615 rows. The complete archive occupies 1,087,894 bytes.

Lowercase `c` and `i` mark 11 non-public ancestors on public inheritance paths. Each record is limited to releases that actually reach it. The member resolver can follow those edges to read 85 public method and 40 field records, including StringBuilder's inherited substring methods. Top-level type lookup, constructor resolution and the public hierarchy exclude these types.

The public declaration rows include constructors under `<init>`. Each method signature can be followed by exception class names from the JVM Exceptions attribute, in declaration order. The sorted `throws.txt` file lists the 1,944 names of methods and simple constructor names with declared exceptions in at least one release. Each name is followed by a hexadecimal bit mask of possible argument counts. A set bit at position n means that at least one declaration accepts n arguments. Variable arity includes the case where the final array is omitted. The high bit covers counts of 63 or more. The filter can rule out unaffected call sites before loading a declaration. A positive match requires a release and overload check. The generic signature preserves thrown type variables such as `X` in `Optional.orElseThrow`, so the caller can narrow the erased `Throwable` using the type of the supplier result.

Regenerate twice and compare the artifacts before changing the baseline. Re-run [the javac matrix](../../../tests/jvm/sdk_matrix.py) and the workspace tests, including API checks without a tools JDK.

## Type inference

The Java resolver and API release checker share an in-process cache of these read-only shards. For a parameterized receiver the resolver can instantiate a declared generic method and project type arguments through its parents. Field types use the same projections. This allows an expression like `System.out.print(value)` to select a `PrintStream` overload without opening a JDK archive. An explicit static field import has priority over a wildcard. Competing wildcard imports from different declaring classes remain ambiguous. The separate erased lookup uses owner, name and arity. It requires every compatible overload, including varargs, to return the same type. A void result, an erased Object or a missing descriptor cannot select an outer overload. This lookup does not verify the SDK's presence or load project classes. Verify availability separately for the configured release.
