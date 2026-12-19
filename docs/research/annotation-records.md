# 注解接口中的成员记录

本分支验证一个影响所有 Java 文件的语法变更。合入前需要重新生成解析器、通过原生测试和相同请求的回放。主开发分支的历史记录见 [Round 10](round10.md)。

## 复现与判定

[Surface.java](../../tests/fixtures/inspections/visibility/annotation-member/Surface.java) 在 JDK 17 工程的导出包中同时声明注解元素、常量、成员枚举、成员记录。Linux 上原组合用例失败，语法树将第 13 行的 `record Item(` 解释为注解元素的类型、名称和左括号，后面只能出现右括号。锁定的 0.23.5 解析表在 `Choice` 处没有有效转移，解析恢复将后续方法带出了原作用域。此时修改可见性、屏蔽 ERROR 节点，都会得到错误的声明关系。

目标是 IDEA Ultimate 2026.3.1 IU-263.8311.190。REA 反编译的 DeclarationParser（9cc2d0078c8e）第 209–210、262–281 和 409–419 行与下列同构建源码一致。

* [parseClassBodyDeclarations](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-syntax/src/com/intellij/java/syntax/parser/DeclarationParser.kt#L186-L214) 在注解体中使用 ANNOTATION_INTERFACE 上下文。
* [parse](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-syntax/src/com/intellij/java/syntax/parser/DeclarationParser.kt#L225-L263) 在解析修饰符后，仍将类关键字和满足条件的 record 交给 parseClassFromKeyword。
* [isRecordToken](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-syntax/src/com/intellij/java/syntax/parser/DeclarationParser.kt#L383-L400) 检查标识符、后续词法单元和语言级别。[parseClassFromKeyword](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-syntax/src/com/intellij/java/syntax/parser/DeclarationParser.kt#L50-L90) 在声明位置重新识别关键字。方法名、字符串和注释须保持原义。

[原有 annotation_type_body](https://github.com/tree-sitter/tree-sitter-java/blob/94703d5a6bed02b98e438d7cad1136c01a60ba2c/grammar.js#L1039-L1061) 的重复项缺少语法中已有的 record_declaration。将该产生式加入成员候选即可复用既有的类型参数、头部、类体和构造器规则。不引入普通接口的方法体，也不更改错误恢复。Java 的原始解析接口不接收语言级别，沿用已有记录语法对顶层和成员类型的处理。本变更仅针对支持记录的有效代码，不宣称兼容所有预览版本或 IDEA 的错误恢复。

## 依赖边界

使用 [tree-sitter-java 0.23.5](https://github.com/tree-sitter/tree-sitter-java/tree/94703d5a6bed02b98e438d7cad1136c01a60ba2c) 的 MIT 授权源码。该版本的 crates.io 构建包只编译预生成的解析表，无法从调用方扩展一条产生式。候选分支将这个依赖放在 `third_party/tree-sitter-java/`。保留上游授权、查询文件及 Rust 绑定的原始字节。修改语法 JSON 和对应的节点类型说明，构建时使用固定版本的 Rust 生成器从 JSON 生成解析表。生成的 C 代码及头文件只写入 Cargo 的 OUT_DIR。构建不下载源码，不执行 JavaScript。

上游绑定对外部函数的那一次 unsafe 封装保持原样（Git blob `4ceacc108fc2b00f6003448e82afcb1512d5b259`）。该函数必须来自本包构建的同名 Java 解析器，返回进程生命周期内有效的只读语言描述，ABI 必须受当前 tree-sitter 支持。不得加载外部动态插件或使用用户提供的语法。Rivo 工作区和新增的构建脚本均禁止自研 unsafe。每次更新先验证上游来源、授权及绑定，若上游包含该产生式且通过相同测试，即移除本地依赖并恢复注册表版本。

## 待验证项

[语法测试](../../crates/syntax/tests/annotation_records.rs) 要求完整、库索引和调用者三种视图中的所有者、类型、构造器、方法和组件的源码位置一致。另测泛型、嵌套空记录、record 同名注解元素、字符串、注释与错误输入。[引擎测试](../../crates/engine/tests/analysis/java_inspections/visibility.rs) 通过 lint_files 对组合输入再次独立断言九个位置、文本、级别和顺序，保留分文件的对照。九项预期来自先前组合用例和已录制的独立声明场景，仍需对这一份组合文件单独录制 IDEA 输出。

```sh
cargo test --locked -p rivo-syntax --test annotation_records
cargo test --locked -p rivo-engine --test analysis java_inspections::visibility
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked --bin rivo
```

对同一批 Java 输入比较解析树、诊断、符号和请求响应，单列解析器生成耗时、编译耗时与冷、热进程性能。ABI、构建依赖和生成器变化的影响需从实测确认。
