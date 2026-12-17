# 本地复核导航结果

从仓库根目录运行。探针只依赖自己准备的 Linux 版 IDEA、公开工具链和本仓库的合成样例。它们不接入个人的 IDE 进程，也不属于 Rivo 的运行时。建议使用独立的 Linux 用户和隔离的工作目录。跟踪模式会在回环地址临时打开调试端口，避免在共享不受信任用户的主机上启用。

## 环境

参考环境使用 IntelliJ IDEA 2026.3.1 `IU-263.8311.190` 完整 Linux 发行版及附带的 JBR 25，Temurin 8u514 完整 JDK（含 `rt.jar`、`ext/nashorn.jar` 和 `src.zip`），Temurin 25 的 `javap`、Rust stable、Python 3.12、MCP Python SDK 1.30.0、Node.js 24 和 [REA](https://github.com/morluto/rea) 7.1.0。IDEA 运行于自己的 JBR，项目语言级别和依赖使用 Java 8。更换项目 JDK 会改变库候选与路径。只执行静态校验时不需要 Python MCP SDK 和 Node。

将 `IDEA_HOME`、`JDK8_HOME`、`JDK25_HOME` 分别指向解压的 IDE 与两个 JDK 根目录。`WORK` 需要是全新目录。建议保证数 GB 可用空间。以下示例把所有临时文件放在已忽略的目录内。

```bash
set -eu
P=tools/compat/navigation/reference
WORK="$PWD/.rivo-work/navigation-$(date +%s)"
mkdir -p -m 700 "$WORK"
python3 -m venv "$WORK/venv"
PY="$WORK/venv/bin/python"
"$PY" -m pip install mcp==1.30.0
npm install --prefix "$WORK/rea" --ignore-scripts --no-audit --no-fund --omit=dev rea-agents@7.1.0
export PATH="$WORK/rea/node_modules/.bin:$PATH"
```

## 提取范围和指令位置

```bash
"$PY" "$P/evidence.py" "$IDEA_HOME" --output "$WORK/rea-output"
"$PY" "$P/verify.py" "$IDEA_HOME" --javap "$JDK25_HOME/bin/javap" \
  --manifest "$WORK/rea-output/manifest.json"
```

* [scope.txt](../../../tools/compat/navigation/reference/scope.txt) 按归档、包和顶级类列出范围，包含这些类的嵌套类。`evidence.py` 使用 `inspect-artifact` 取得已验证的条目，按 `occurrence_id` 调用 `extract-artifact`。逐项检查归档和条目摘要、归档原始字节、提取范围以及重复或缺失条目。
* [verify.py](../../../tools/compat/navigation/reference/verify.py) 可独立运行。省略 `--manifest` 时从发行包直接读取，并检查固定构建、[归档摘要](../../../tools/compat/navigation/reference/archives.sha256)和按路径排序的类文件摘要。传入清单时再对照 REA 的每个结果。随后以 `javap` 逐类校验[关键方法的指令位置](../../../tools/compat/navigation/reference/branches.tsv)，要求每行只能匹配一个重载。BCI 是方法内字节码偏移，不是 Java 源码行号。
* 固定范围为 54 个归档、550 个顶级类、1,115 份类文件。1,242 个关键位置来自 95 个类的 223 个方法。复核某个具体方法时，可用 `"$JDK25_HOME/bin/javap" -p -s -c -l` 读取提取目录内的单个 `.class`，结合调用者、异常表和局部变量表确认分支。不能把旧位置直接迁移到新构建。

本次另用 Vineflower 1.12.0 和 CFR 0.152 分别处理同一批关联类。Vineflower 合并依赖后仍有五处方法没有完整高级语言结果，包括 `isPresentableCallNode`、`safeUsageViewText`、`looksLikeVfsUrl`、覆盖搜索超时的协程和并发任务的一个 `toString`。CFR 对部分协程与控制流有警告，`IndexStorageLockingBase.lockMaybeCancellable` 和 `PersistentBTreeEnumerator.enumerateImpl` 出现反编译异常。两边都不能代替原始指令。与选择直接相关的前两个方法按有效性、文件、名称、展示回退与异常分支核对。`mapNavigationItem` 和 `toPsiElement` 的类型分派另查 JVM `typeSwitch`。分支位置、直接函数输出与 MCP 观察各自验证不同问题。

## 直接函数对照

```bash
"$PY" "$P/direct.py" "$IDEA_HOME" --output "$WORK/direct"
```

[本地 Rust 探针](../../../tools/compat/navigation/reference/rust)由 Cargo 构建为 `rivo-jvm` 的 `idea-reference` 示例。它按路径加载 JBR，在独立进程中通过 JNI 调用安装包里的原始函数，不启动 IDE。模式测试使用发行包中的 `McpChooseByNameViewModel`，用 JDK 代理提供分隔符和未被访问的项目接口。输入由 [inputs.py](../../../tools/compat/navigation/reference/inputs.py) 生成。校验行数、列数、原始输入和整份 TSV 的 SHA-256，包括空列和顺序。不同构建、形状变化或摘要变化均以失败退出。

| 文件 | 行数 | 核对内容 |
|---|---:|---|
| `signatures.tsv` | 12,300 | 分隔符、签名、括号、名称变体 |
| `thresholds.tsv` | 14,526 | 长模式切换、空格、星号、大小写、UTF-16 |
| `fallback.tsv` | 135 | 回退匹配与前缀条件 |
| `patterns.tsv` | 62,720 | 两个模型的局部模式、变换和限定名 |
| 合计 | 89,681 | 单次执行。重复执行不累加样本数 |

## 端到端 MCP 与观察

```bash
for origin in project binary mirror mismatch
do
  "$PY" "$P/live.py" "$IDEA_HOME" --jdk8 "$JDK8_HOME" \
    --origin "$origin" --output "$WORK/$origin"
done
"$PY" "$P/live.py" "$IDEA_HOME" --jdk8 "$JDK8_HOME" --trace \
  --javap "$JDK25_HOME/bin/javap" --output "$WORK/project-trace"
"$PY" "$P/trace_checks.py" "$WORK/project-trace"
"$PY" "$P/index_order.py" "$IDEA_HOME" --jdk8 "$JDK8_HOME" \
  --javap "$JDK25_HOME/bin/javap" --output "$WORK/order"
```

[fixture.py](../../../tools/compat/navigation/reference/fixture.py) 用真实 `javac` 编译样例。`project`、`binary`、`mirror`、`mismatch` 只改变局部类样例的归属和源码附件。排序样例同时包含两个项目包、三个有源码的库和三个纯二进制库。所有 JAR 均在本机生成。

每次运行只启动专用的无头 MCP 实例，配置、SDK 表、插件目录、索引、日志与用户主目录均隔离。仅开放 `search_symbol` 与 `analyze_calls`。每个布局包含 55 条搜索、86 条调用请求，合计 141 条。保留生成的工程、`idea.json` 和进程日志，丢弃本次临时索引。每个输出目录只用一次。不能用未完成的采集替代校验通过的响应。

`--trace` 会先校验归档和指令，再由 [Rust 观察器](../../../tools/compat/navigation/reference/rust/observe)通过 [JDWP](../../../crates/jdwp) 读取这个进程的局部变量、字段与对象标识，不调用目标对象的方法。跟踪事件存为 `events.tsv`，每条请求在 `idea.json` 中有对应的起止字节偏移。按以下顺序排查。

| 事件 | 核对内容 |
|---|---|
| `contributor`、`plan` | 模型、范围内的贡献器、完整与局部模式、两种限额和上下文 |
| `weighers`、`compare` | 运行时比较器顺序、首个不同项和已经计算出的权重 |
| `map` | 导航对象、目标位置、去重后的集合大小和停止条件 |
| `window`、`source` | 类型和符号轮次的剩余额度，输入途径与标志 |
| `plain`、`fallback`、`selection` | 候选对象、名称比较、身份键和最终数目 |
| `related`、`implicit`、`reference`、`usage` | 接收者关系、隐式构造、同一引用再次进入和次数合并 |

`index_order.py` 单独观察索引键。四轮依次是首次建库、复用索引反转声明、加入无关项和反序源码全新建库。这组测试检查 189 个名称的首次枚举和最终排序。长时间运行或调试会影响超时，需与不带断点的结果对照。

## 编译类访问顺序

```bash
"$PY" "$P/live.py" "$IDEA_HOME" --jdk8 "$JDK8_HOME" --owners \
  --javap "$JDK25_HOME/bin/javap" --output "$WORK/owners"
JAVA_HOME="$JDK8_HOME" RIVO_TEST_OWNER_TRACE="$WORK/owners" \
  cargo test --locked -p rivo-classpath --lib compiled_children_in_visit_order -- --ignored --nocapture
```

`--owners` 与常规 `--trace` 分开运行。它针对 [32 个 JDK 8 类](../../../tools/compat/navigation/reference/cases.py) 逐个记录 `visit` 和 `scan`。测试按每条请求的字节范围检查连续序号和总数，再独立读取相同 JDK 的 `rt.jar`，逐项核对节点类型与顺序。参考运行包括 59,992 个位置。缺失记录或次序不同均会失败，报告首个分歧位置。测试只需本机采集的两个文件 `idea.json` 和 `events.tsv` 以及同一 JDK，不需要再次启动 IDE。

## 严格重放

```bash
cargo build --locked --release --bin rivo
"$PY" "$P/replay.py" "$WORK/project" --jdk8 "$JDK8_HOME" \
  --binary target/release/rivo --output "$WORK/project-rivo.json"
```

重放前校验参考构建、请求集、完整性和 JDK 版本。请保留生成的项目和 SDK 的原始路径，外部库路径与相对位置有关。用新的缓存启动 Rivo 严格模式，以同一组请求按顺序比较 `isError` 和实际值。字段顺序不影响 JSON 对象相等性，数组顺序、文本、行列、路径、次数和分页信息都保留。出现差异时仍写入全部结果和不同的样例名，退出码为 1。可把 `project` 换成另外三个布局分别运行。此工具是差异探测器，不能把退出码 1 当成已通过。

参考端的稳定行为断言与两个进程的完全相等比较分开。IDEA 的平局次序可能变动，见[局部对象选择](call-target.md)。要确认一次真实回归，应先复跑相同环境，使用能触发和不能触发该分支的两个输入，追溯首个不同的模型、候选、身份或引用。禁用插件、调整预期值或删除外部依赖都不能证明已修复。

`WORK` 可能包含本地路径、原始类文件、日志和未归一化结果。请保留在本机并遵循发行包许可，不要提交归档、反编译文本或真实项目数据。
