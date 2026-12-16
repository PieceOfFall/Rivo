# JDK external annotations

Rivo generates the table in this directory from the java and javax package metadata in [IntelliJ Community at idea/263.8311.190](https://github.com/JetBrains/intellij-community/tree/idea/263.8311.190/java/jdkAnnotations/resources). Copyright (C) JetBrains s.r.o. The upstream open source material is subject to the [Apache License 2.0](Apache-2.0.txt). See the [notice](NOTICE.txt) and [input blob IDs](source-blobs.txt). These files concern the external metadata only.

[The offline conversion](../../../../tools/metadata/jdk_annotations.py) verifies all 48 inputs against their Git blob IDs before creating a table. It keeps org.jetbrains.annotations entries, removes concrete type arguments from declaration keys, keeps declared type variables and separates parameter indices from member declarations. The table stores annotation attributes as pairs of tab-separated fields. Each row has a declaration key, a slot and an annotation name, followed by those pairs. A dash denotes the declaration. Named type parameters have angle brackets. Parameter indices start at zero. There are 5,163 rows for 2,798 keys.

Run from the repository root, pointing COMMUNITY to a checkout of that revision.

```sh
python3 tools/metadata/jdk_annotations.py "$COMMUNITY/java/jdkAnnotations/resources" target/annotations.tsv
cmp target/annotations.tsv crates/java-se/data/annotations/index.tsv
```

The generated file has SHA-256 `8be57b6abc685963df89fbc5aa3b2f24efb36a3fb2dc9042703d4a8d655f0cb0`. A ZIP of the exact same resources is accepted as an alternative input. The runtime only needs the compiled Rust binary. These annotations enrich declarations found in the chosen SDK. They cannot establish that an API exists for an earlier Java release.
