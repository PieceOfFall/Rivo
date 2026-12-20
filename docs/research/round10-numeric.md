# Round 10 数值检查对照

## 复现场景

Apache Commons Lang 的 `Conversion.java` 第 1199 行出现两条 Rivo 缺失的检查。为隔离整数位宽，在同一 IDEA Ultimate 2026.3.1（IU-263.8311.190）会话使用独立的 Java 17 语言级别模块、Temurin 21、默认检查配置，分别在索引就绪后对 `src/check/Mask.java` 和 `src/check/Bits.java` 调用 `lint_files`，传入 `min_severity="warning"`、`timeout=90000`。[测试](../../crates/engine/tests/analysis/java_inspections/numeric.rs)保留两个实录输入和返回顺序。

| 输入 | 行、列 | inspectionId | 描述 |
|---|---|---|---|
| [Mask.java](../../tests/fixtures/inspections/numeric/Mask.java) | 3, 51 | NegativeIntConstantInLongContext | Negative int hexadecimal constant in long context |
| 同上 | 3, 51 | PointlessBitwiseExpression | '0xffffffff & src >> shift' can be replaced with 'src >> shift' |
| [Bits.java](../../tests/fixtures/inspections/numeric/Bits.java) | — | 无 | 仅在字面量后添加 L |

记录中两条检查都在同一位置开始。它们有不同的范围、检查配置和抑制 ID。检查[注册项](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-backend/resources/META-INF/InspectionGadgets.xml#L125-L132)均默认为 WARNING。对照前 Rivo 的检查入口没有注册这两个 ID。

## 根因和实现依据

REA 核对分发包 `plugins/java/lib/modules/intellij.java.analysis.impl.jar`（本地归档摘要前缀 `fd11dec28f82`）的 `com.siyeh.ig.bitwise` 下两个检查类。以下链接固定同一构建的社区版源码以便复核。

* [负十六进制常量检查](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/bitwise/NegativeIntConstantInLongContextInspection.java#L36-L86)分开访问字面量和引用。引用需解析到 final 变量，再剥去初始化器外层括号检查原始字面量。数值折叠会把 `0xffffffff`、`-1` 和引用其他常量的别名混在一起。仅第一种是负的十六进制 int 字面量。作用域、隐式 final 和限定引用均影响结果。
* [期望类型](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/ExpectedTypeUtils.java#L104-L120)跳过包裹待测表达式的括号。分别考察[声明、数组和运算提升](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/ExpectedTypeUtils.java#L167-L274)、[赋值、条件和返回值](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/ExpectedTypeUtils.java#L409-L468)及[已选重载的参数](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/ExpectedTypeUtils.java#L683-L701)。移位按每个操作数自己的一元提升判断。显式转换不会把外面的 long 期望传给其内部。若在 assertEquals 实参中，另有 int 类型实参时跳过。
* [位运算检查](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/bitwise/PointlessBitwiseExpressionInspection.java#L243-L357)先收集同级操作数，再分别考虑零、全一、结构等价、按位取反、类型和副作用。默认配置下零要求直接字面量，全一使用[数值字面量规则](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/JavaPsiMathUtil.java#L170-L183)。因此 `0xffffffffL` 表示正的 4294967295，扩到 long 后高 32 位为零。无后缀的 int 值为 -1，扩到 long 后每一位都是 1。
* [建议文本](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/bitwise/PointlessBitwiseExpressionInspection.java#L92-L212)从左到右选择第一次可化简的位置，保留未替换的操作数和标点，按结果类型选择常量后缀。原表达式按[问题描述器](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/platform/analysis-impl/src/com/intellij/codeInspection/ProblemDescriptorUtil.java#L68-L96)截断和压缩空白。IDEA 注册的是整个运算表达式。

## 验证状态

上述两个 Java 文件来自 IDEA 实录。其余输入是根据实现推导的回归用例，覆盖改动前后常量数值相同的跨文件编辑、遮蔽、括号、重载、变参、复合赋值、移位、等价、带副作用的表达式和独立抑制。终端恢复后，按固定构建录制 12 份 Java 文件的两种公开请求。增量和取消另外在 Rust 测试中执行。

```bash
cargo test --locked -p rivo-engine --test analysis java_inspections::numeric
cargo test --locked -p rivo-engine --test analysis java_inspections::discarded
cargo test --locked -p rivo-java --test index final_literal_candidates
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --bin rivo --locked
```

### 初始化器与期望类型的候选实现

在语法单元里按本地声明顺序记录 final 负十六进制 int 初始化器的编号，使用 `syntax-v57.redb` 隔离旧缓存。二进制类文件没有字面量拼写，保持空集。每个不可变快照按需建立索引。只保留倒排表里有引用的字段名，每个名字保存一个声明编号，按名字排序。只改引用也会触发[快照更新](../../crates/java/src/index/update.rs)，旧快照的结果保持不变。查询入口、索引构建、引用筛选和发布前都检查请求预算。

[候选查询](../../crates/java/src/resolve/numeric.rs)使用字段名和本文件局部声明名的并集。名字较少时按名称获取当前文件的倒排表切片。名字多于当前文件的引用总数时逐个检查文件内引用，用二分查找确认字段名。两个入口都只保留值引用，调用同一解析器确认实际声明，排除参数，再按声明编号核实初始化器。按名称去重不会把不同位置的同名引用合并。两条路径按文件内引用编号返回，后续期望类型检查相同。

[Bindings.java](../../tests/fixtures/inspections/numeric/Bindings.java)在有无 256 个额外字段及其引用的情况下都应报告 4 处。另有[只改引用的增量与取消测试](../../crates/java/tests/index.rs)，先建立没有同名引用的快照，再引入限定引用，最后改成同名参数。独立离线模型对两种候选枚举和全量值引用枚举进行了差分检查。原生测试已通过，发布版计时见下文。

期望类型复用已有的类型解析、数值提升、方法重载及函数式接口结果。连续的同种中缀运算按 [Pratt 解析器](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-syntax/src/com/intellij/java/syntax/parser/PrattExpressionParser.kt#L880-L906)聚合。泛型目标解析、复杂条件分支和 switch 表达式仍受已有类型系统限制。推断不出目标时不发出这条诊断。

### 位运算候选实现

操作数取自同种运算符的左结合链。单独检查括号内的表达式。找到第一个替换位置后仍检查所有操作数类型。移位结果的位宽只取决于左操作数。对直接字面量、负号和括号采用不同的零与全一判定。配置 `m_ignoreExpressionsContainingConstants=false` 时走现有 Java 常量求值路径，复用同一语法树、类路径、循环保护和请求预算。

[等价比较](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/EquivalenceChecker.java#L918-L972)保留原始字面量的类型和值，检查引用声明、接收者和数组下标。[可交换性](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-api/src/com/intellij/psi/util/PsiPrecedenceUtil.java#L85-L98)仅在二元操作允许时使用。[副作用](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/SideEffectChecker.java#L187-L235)和[异常契约](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/SideEffectChecker.java#L320-L331)会影响是否能合并重复求值。现阶段支持已确认的简单读取、非 volatile 字段 getter 和部分显式纯度契约。未证明安全的调用不据此合并。IDEA 更广泛的纯度推断、部分可交换表达式、带异常的契约及不完整代码仍需对照。替换前缀按 [CommentTracker](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/CommentTracker.java#L75-L88) 和 [ParenthesesUtils](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/ParenthesesUtils.java#L99-L105) 考虑优先级。区分操作数内和运算符旁的注释。

离线使用上游 Java、Rust 语法表和独立词法处理器检查了首批 10 份 Java 输入及新增的 [Edges.java](../../tests/fixtures/inspections/numeric/Edges.java)。独立模型复核首批用例默认设置下预期的 18 个十六进制和 24 个位运算位置。另核对 Edges 的 12 个诊断位置及表达式源范围。该模型只用于复核测试输入和期望，不能提供 Rust 编译、运行时性能或 IDEA 一致率。完整批次的 `more` 字段按现有序列化规则省略，严格模式还会省略干净文件。两个掩码同时调用 `get_file_problems` 和 `lint_files` 检验。

### 块式 lambda 中的返回表达式

[InspectionRunner](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/platform/lang-impl/src/com/intellij/codeInsight/daemon/impl/InspectionRunner.java#L445-L455)在当前检查关注的元素集合上逐一派发访问。方法返回值检查不拥有返回表达式的其他检查。[ExpectedTypeUtils](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/ExpectedTypeUtils.java#L460-L468) 对 return 委托给 [PsiTypesUtil](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-api/src/com/intellij/psi/util/PsiTypesUtil.java#L401-L412)。后者查找最近的方法或 lambda，遇到 lambda 则使用[函数式接口方法的替换后返回类型](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-api/src/com/intellij/psi/LambdaUtil.java#L54-L75)。

[LambdaFrames.java](../../tests/fixtures/inspections/numeric/LambdaFrames.java) 将相同的十六进制值放在表达式体和块体、不同返回类型的接口、外层方法和显式转换里。另有一处无需推断函数式返回类型的移位。Rivo 在 lambda 边界清空外层方法，原遍历对无方法的 return 提前 continue，连子节点也不入栈。在这份语法树上重放遍历控制流，8 个相关表达式只访问到 3 个。调整后的遍历预期到达全部 8 个，随后才由各检查决定是否报告。原生数值回归 11 项通过，包含块式 lambda 用例。

共享遍历还会经过方法调用。[IgnoreResultOfCallInspection](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-impl-inspections/src/com/siyeh/ig/bugs/IgnoreResultOfCallInspection.java#L257-L263) 先询问 [ExpressionUtils.isVoidContext](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/ExpressionUtils.java#L1494-L1511)，独立表达式语句和直接用作 lambda 表达式体的调用分开处理。块中 `return s.trim();` 的调用以返回语句为父级，结果已使用。[公开接口测试](../../crates/engine/tests/analysis/java_inspections/discarded.rs) 在同一块里先单独调用 `s.length();`，再返回 `s.trim()`，预期仅前者触发 `IgnoreResultOfCall`。这组预期来自上述源码，尚未录制。

### 连续的相等和不等比较

[Java 解析器](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-syntax/src/com/intellij/java/syntax/parser/PrattExpressionParser.kt#L57-L64)把相等比较交给[同一运算符的连续解析](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-syntax/src/com/intellij/java/syntax/parser/PrattExpressionParser.kt#L880-L906)。当相邻运算符相同时，三个或更多操作数属于一个 PSI 节点。[ComparisonUtils.isEqualityComparison](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/ComparisonUtils.java#L83-L89)按节点和运算符判断，不限制操作数个数。[ExpectedTypeUtils](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/ExpectedTypeUtils.java#L212-L269) 先要求各操作数有已知的类型。相等比较只对前两个操作数考虑数值提升，此后操作数只可能有布尔期望类型。关系运算符另有限制，必须正好有两个操作数。

[Expected.java](../../tests/fixtures/inspections/numeric/Expected.java) 里的 `0xffffffff == wide == a` 和 `wide != SOURCE != a != b` 首先将 int 与 long 比较。Rivo 原先在最外层读取左右节点，左边已经是布尔值，丢失了第一次数值提升。用例同时覆盖 int 对 int、显式转换、混用两种相等运算符和带括号的比较。以上为同构建源码推导，尚待 IDEA 录制和原生测试。

### 位运算分组的遍历成本

[IDEA 的位运算访问者](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/bitwise/PointlessBitwiseExpressionInspection.java#L262-L296) 按一个 PSI 节点检查整组操作数。Rivo 需要把 tree-sitter 中同符号的左结合链还原成这一组。原实现逐个节点调用 `parent()` 来排除非根节点。[tree-sitter 0.26.13 的 ts_node_parent](https://github.com/tree-sitter/tree-sitter/blob/v0.26.13/lib/src/node.c#L547-L560) 每次从树根寻找目标节点。

[文件检查](../../crates/inspect/src/source.rs)现在只向直接左孩子传递位运算符。子节点与传入的运算符相同就不再启动一次位运算检查，但仍传递自己的运算符。右操作数、不同的运算符、括号都会形成独立分组。其他检查继续访问全部节点。[Bitwise.java](../../tests/fixtures/inspections/numeric/Bitwise.java) 同时检验位置、次数和替换文本。

单独考虑 `x` 后接 2,048 个 ` | 0` 的左结合链。旧分组判定有 2,048 次父节点查询，仅二元祖先就需要经过 2,096,128 次。新分组判定在各节点读取一次左孩子，共 2,048 次，位运算检查入口仍为 1 个。独立模型按语法树比较了 252 份可直接解析的 Java 输入和 9,317 个生成的混合表达式，访问顺序和分组入口一致。该比较只覆盖分组判定。额外的栈字段、普通文件开销、实际耗时和最终响应还需原生回放。

### 表达式等价与连续操作数

[PointlessBitwiseExpressionInspection](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/bitwise/PointlessBitwiseExpressionInspection.java#L298-L313) 去除可能存在的一层按位取反，比较相邻操作数的等价性，另行排查副作用。[EquivalenceChecker](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/EquivalenceChecker.java#L738-L749) 跳过表达式外层的括号后先比较 PSI 节点类。连续相同运算符形成的多元表达式与显式括号形成的二元表达式属于不同节点类。

* [多元比较](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/EquivalenceChecker.java#L1253-L1259) 要求运算符、个数、操作数顺序一致。Rivo 原先递归比较 tree-sitter 的二元左子树，最内层两个操作数可能被错误交换，导致 `(x+y+z) ^ (y+x+z)` 被判为等价。`((x+y)+z) ^ ((y+x)+z)` 有显式分组，内层加法仍然可以交换。
* [二元比较](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/EquivalenceChecker.java#L1261-L1279) 依据 [PsiPrecedenceUtil](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-api/src/com/intellij/psi/util/PsiPrecedenceUtil.java#L85-L98) 确认运算符及非字符串结果类型。可交换的两个操作数会[按去括号后的 PSI 类和文本排序](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/EquivalenceChecker.java#L137-L141)，再[逐项比较](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/EquivalenceChecker.java#L1312-L1339)。同类元素按 Java 的 UTF-16 字符串顺序配对。字面量的[类型和值](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/siyeh/ig/psiutils/EquivalenceChecker.java#L918-L927)在配对后比较。无条件尝试两种排列会扩大等价范围。

[Equivalence.java](../../tests/fixtures/inspections/numeric/Equivalence.java) 新增连续与嵌套加法、相同声明的不同限定方式、相同整数的不同进制等用例，正反例按上述实现推导，并在固定构建中单独录制。

## 分开复测两处性能改动

[数值检查基准](../../benchmarks/strict_numeric.py)调用[严格回放](../../benchmarks/strict_replay.py)。在 Linux 上每组创建独立的临时工程。每轮交替两个发布版的先后顺序，每个进程用独立缓存，同一进程依次执行冷、热两遍。脚本默认每遍按文件单独调用 32 次，本次使用 128 次 `lint_files`。首行记录输入内容的摘要和每份文件的预期数值诊断。计时在收到响应时结束。随后核对文件、错误、数值检查 ID、位置、级别、顺序和次数，还要比较前后版本完整响应的指纹。基准不接受空结果、超时、未分析或被截断的批次。

| 对比提交 | 场景 | 含义 |
|---|---|---|
| `dd147448` → `10bced0d` | sparse / dense | 两组都读取接口字段，另有同名参数作反例。dense 在目标文件以外增加 4,096 个有引用的字段 |
| `4c1f7e9f` → `6e6e8706` | arithmetic / bitwise | 分别增加 256 个加法或按位或运算符。只有位运算组应额外报告一次无效位运算 |

下面的命令在包含上述提交的分支根目录执行，要求已装 Rust stable、项目依赖及 Python 3。四个版本共享一个临时编译目录，保留各自的可执行文件。比较时都使用当前分支的基准脚本。

```bash
set -eu
bench_dir=$(mktemp -d)
for rev in dd147448 10bced0d 4c1f7e9f 6e6e8706
do
  mkdir "$bench_dir/$rev"
  git archive "$rev" | tar -xf - -C "$bench_dir/$rev"
  cargo build --manifest-path "$bench_dir/$rev/Cargo.toml" --locked \
    --release --bin rivo --target-dir "$bench_dir/target"
  cp "$bench_dir/target/release/rivo" "$bench_dir/rivo-$rev"
done
for scenario in sparse dense
do
  python3 benchmarks/strict_numeric.py "$scenario" --files 128 --rounds 11 \
    --compare-bin "$bench_dir/rivo-dd147448" --bin "$bench_dir/rivo-10bced0d"
done
for scenario in arithmetic bitwise
do
  python3 benchmarks/strict_numeric.py "$scenario" --files 128 --rounds 11 \
    --compare-bin "$bench_dir/rivo-4c1f7e9f" --bin "$bench_dir/rivo-6e6e8706"
done
```

两组之间有相等比较的语义变更，不能将第一组基线与第二组结果当作纯性能对照。合成输入只用于隔离改动，真实工程仍按[第十轮测量方法](../PERFORMANCE.md#第十轮真实工程回放)另行回放。

### 原生配对结果

Linux x86-64、4 个可用 CPU、Rust 1.100.1，release 构建。每个场景有 11 轮，每轮各版都跑冷、热两遍。每个场景的 44 组响应摘要一致。总耗时取 128 个请求在各轮的中位数，P95 先在每轮内按请求求值，再取各轮的中位数。时间单位为毫秒，内存为进程峰值 RSS 的中位数，单位 MiB。

| 场景 | 缓存 | 总耗时，前 → 后 | 单次 P95，前 → 后 | 峰值 RSS，前 → 后 |
|---|---|---|---|---|
| sparse | 冷 | 110.590 → 106.492 | 1.206 → 1.165 | 24.77 → 24.95 |
| sparse | 热 | 88.339 → 90.214 | 1.014 → 1.120 | 24.78 → 24.96 |
| dense | 冷 | 207.767 → 149.937 | 1.801 → 1.157 | 32.13 → 32.18 |
| dense | 热 | 123.442 → 75.135 | 1.367 → 0.878 | 32.14 → 32.18 |
| arithmetic | 冷 | 270.135 → 294.043 | 2.987 → 2.838 | 25.93 → 26.03 |
| arithmetic | 热 | 248.638 → 236.269 | 3.125 → 2.698 | 25.99 → 26.07 |
| bitwise | 冷 | 507.051 → 319.649 | 4.673 → 2.961 | 26.09 → 26.21 |
| bitwise | 热 | 501.461 → 270.578 | 5.560 → 2.862 | 26.15 → 26.27 |

dense 和 bitwise 热缓存分别为原速度的 1.64 和 1.85 倍。sparse 热缓存和 arithmetic 冷缓存的总耗时上升，分别为 2.1% 和 8.9%。该结果仅适用于这两对版本及这些合成输入。

### IDEA 对照

Linux IU-263.8311.190、Temurin 21.0.13.1、索引就绪。对 Bindings、Bits、Bitwise、Calls、Controls、Edges、Equivalence、Expected、LambdaFrames、Mask、Masks、Use 逐文件调用两种工具。与 de25037 的 release 比较，两个数值检查在 `lint_files` 中各版共 77 条，保留重复次数后 12/12 文件内容相同，9/12 顺序也相同。`get_file_problems` 没有检查 ID，按同文件对应数值诊断的消息筛选，两版均 77 条，12/12 内容、10/12 顺序相同。计入文件中的其他检查以及完整顺序后，24 个请求只有 7 个严格一致。

在原始 `lint_files` 回放中，Controls、LambdaFrames 和 Mask 的两个检查输出顺序不同。另启 IDEA 进程对这三个文件各重放七轮，进程内七轮的顺序稳定，但 Controls 和 Mask 的首次顺序与重放不同。LambdaFrames 的跨行诊断次序在两次启动中一致，仍与 Rivo 有差异。不能把全部顺序差异归于启动时机。
