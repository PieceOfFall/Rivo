# 性能预算

目标机器为 Linux、4 核、16 GiB、依赖已下载、约 10 万行 Java 代码。以下是目标值。

| 指标 | 上限 |
|---|---:|
| 空启动 | 100 ms |
| 恢复已有索引 | 1 s |
| 冷索引 | 30 s |
| 空闲常驻内存 | 100 MB |
| 索引就绪后常驻内存 | 512 MB |
| 符号搜索 P95 | 30 ms |
| 定义跳转 P95 | 50 ms |
| 查找引用 P95 | 100 ms |
| 单文件重建 P95 | 100 ms |
| 增量诊断 P95 | 300 ms |
| 空闲 CPU | 1% |

不能用单次查询代替 P95。另记录 Spring Framework 等大型项目的结果和全部外部子进程峰值。

## 可复现测量

Linux 上运行以下两项。第一项通过标准输入输出连接真实 MCP 进程。生成的 1000 个 Java 文件均为 100 行，每个类都引用另一个类的同名方法。统计查询必须返回正确文件和方法，增量更新必须找到新名字，诊断必须定位新写入的错误。P95 采用顺序统计量，每类取 100 次。五秒空闲 CPU 只统计主进程。第二项在每个实际项目使用独立缓存，每次启动新进程，包含退出时间。

```sh
cargo build --release --locked
python3 benchmarks/roundtrip.py --samples 100
python3 benchmarks/index.py fixtures/spring-petclinic fixtures/RuoYi-Java8 fixtures/RuoYi-Vue fixtures/spring-framework
```

### JDK 8 的 10 万行工程

2026-12-16 在 Linux x86_64、4 核配额下，使用 Temurin 8u514 和启用语法缓存 v35 的 release 版本。通过真实 stdio MCP 调用 `python3 benchmarks/roundtrip.py --files 1000 --samples 160 --idle-seconds 5`。这批生成代码有 19,000 个符号、92,000 个引用，无语法错误。

* 从启动到协议就绪为 7.93 ms。首次建索引 209.19 ms。新进程从磁盘载入了全部 1,000 个文件，耗时 28.97 ms。磁盘缓存 8.10 MiB。
* 初始 RSS 11.7 MiB，恢复索引后 47.6 MiB，查询和编辑完成后 52.8 MiB。随后 5 秒的 CPU 读数为 0%，低于该采样窗口的计时分辨率。
* 下表每项有 160 次测量。生成文件的类型和依赖比较简单，真实项目的加载和诊断开销另列。

| 操作 | P50 | P95 | 最大值 |
|---|---:|---:|---:|
| 符号搜索 | 0.074 ms | 0.189 ms | 3.872 ms |
| 定义跳转 | 0.093 ms | 0.193 ms | 0.336 ms |
| 查找引用 | 0.165 ms | 0.339 ms | 5.644 ms |
| 单文件重建 | 2.753 ms | 4.921 ms | 15.731 ms |
| 增量诊断 | 2.544 ms | 4.692 ms | 9.203 ms |

## 工程和调用开销

使用 [测试策略](TEST_STRATEGY.md) 指定的工程版本。在样本所在目录的上级运行时，把下列路径替换为实际检出位置。检查 Java 8 工程时将 `JAVA_HOME` 指向 JDK 8，独立设置 `RIVO_TOOLS_JAVA_HOME`。检查 Spring Framework 样本时使用 JDK 25。

```sh
python3 benchmarks/diagnostics.py fixtures/RuoYi-Java8 --files 266
python3 benchmarks/inspections.py fixtures/RuoYi-Java8 --files 266 --batch 80
python3 benchmarks/call_hierarchy.py --sdk --rounds 20 --max-p95-ms 30
python3 benchmarks/inspections.py fixtures/spring-framework --files 9302 --batch 80 --rounds 3
```

整批检查通过 MCP 调用 `lint_files`。冷、暖两轮都新建进程。暖轮使用冷轮写入的磁盘缓存，仍需解析控制流并生成诊断。用 `--compare-bin /path/to/previous/rivo` 交替测量两个版本时，驱动会校验逐文件响应是否相同。诊断规则发生变化时，先用 `--report` 分别保存并核对差异。

### Java 集合与成员检查

2026-12-16 在同一台 Linux 机器上用 JDK 25 检查 Spring Framework 的 9,302 个 Java 文件，命令见上方 `inspections.py`，每批 80 个文件。三轮各有独立的空缓存。六次扫描均给出相同的 6,164 条诊断，文件无遗漏、超时或错误级别的报告。表内为各阶段三次测量的中位数，全部进程的最高 RSS 为 346.0 MiB。

| 阶段 | 墙钟时间 | CPU 时间 | 峰值 RSS |
|---|---:|---:|---:|
| 冷扫描 | 18.51 s | 25.73 s | 345.4 MiB |
| 暖扫描 | 15.40 s | 15.66 s | 338.6 MiB |

与 `adbe83a` 的 5,123 条诊断比较，新增 1,839 条、减少 798 条。差异主要来自未使用的构造器、方法和参数，以及对 Lambda 输入的处理。新增的两个 `DataFlowIssue` 都指向测试中故意对空列表执行的 `get(1)`。此处只验证扫描的完整性和重复性，框架在运行时创建的对象还可能引发误报。IDEA 响应一致性见[独立回放](MCP_COMPATIBILITY.md#java-8-全工具回放)。

### 2026-12-16 参考读数

Linux x86_64、4 核配额，源码和缓存位于本机。一次完整的 Spring Framework 扫描包含 9,302 个 Java 文件、4,932 条警告及以上级别的问题。冷启动 25.32 秒，暖启动 20.24 秒，进程峰值分别为 332.5 和 333.9 MiB。这是单个冷暖对，不能作为 P95，也不能据此推断与 IDEA 的速度差。

同一环境中复测常见方法名的契约匹配和重复 getter 的空值分析，先后运行旧、新、新、旧四组。每组进程独立，表里给出每个版本两次的中位数。旧版对应 `6a53a10`。同一版本两次导出的逐文件报告完全一致。

| 版本 | 阶段 | 墙钟时间 | CPU 时间 | 峰值 RSS |
|---|---|---:|---:|---:|
| 旧版 | 冷 | 24.04 s | 32.69 s | 336.8 MiB |
| 新版 | 冷 | 23.19 s | 31.30 s | 342.4 MiB |
| 旧版 | 暖 | 19.87 s | 20.20 s | 334.6 MiB |
| 新版 | 暖 | 20.47 s | 21.18 s | 336.0 MiB |

新版有 5,008 条诊断，新增 167 条、减少 91 条，全部来自 `DataFlowIssue`。两次暖扫描的中位数增加了 0.60 秒。检查结果不同且样本较少，不能从这里推断稳定的速度变化或诊断准确率。

### 类型名缓存

用 `484cdc2` 和只增加[快照内名称缓存](ARCHITECTURE.md#java-类型名解析)的版本交替运行 `benchmarks/inspections.py --batch 80 --compare-bin`。两版共用工程目录，每轮独立创建索引目录。每个表格单元先列基线，再列新版，数值取各自的中位数。每轮都核对诊断内容和顺序。

| 工程 | JDK | 文件 | 诊断 | 轮数 | 冷扫描 | 暖扫描 | 暖扫描 CPU | 暖扫描峰值 RSS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| RuoYi Java 8 | 8 | 266 | 416 | 5 | 389 → 343 ms | 283 → 284 ms | 280 → 270 ms | 42.4 → 41.7 MiB |
| RuoYi Vue | 21 | 266 | 411 | 5 | 352 → 326 ms | 279 → 261 ms | 270 → 260 ms | 42.7 → 41.8 MiB |
| Spring Petclinic | 21 | 50 | 6 | 30 | 82.0 → 82.5 ms | 65.7 → 64.1 ms | 55 → 55 ms | 30.4 → 29.4 MiB |
| Spring Framework | 25 | 9,302 | 5,008 | 4 | 20.90 → 20.13 s | 17.51 → 16.16 s | 17.90 → 16.51 s | 336.2 → 335.5 MiB |

Spring Framework 暖扫描耗时减少约 7.7%，CPU 时间减少约 7.8%。冷扫描 CPU 时间从 27.96 秒变为 27.90 秒，峰值 RSS 从 337.5 MiB 变为 338.3 MiB。Petclinic 首次五轮的暖扫描从 82 ms 增至 94 ms，单独重复 30 轮没有复现这一差距。小工程中进程启动和调度对总时间影响较大。以上数据只比较类型名解析的改动。

### JDK 8 调用树

在同一台机器用 Temurin 8u514 和 `benchmarks/call_hierarchy.py --sdk --rounds 20` 交替运行旧版和 SDK 反射改动，每个版本六轮。每轮使用独立冷缓存，经过预热后轮换七个请求共 140 次，再重启进程使用这轮的缓存。表格给出六轮的中位数，P95 一列为各轮 P95 的中位数。两版的 `String.trim` 调用方有变化，其余六项结果摘要相同。RSS 和进程峰值由 Linux 进程状态读取。

| 版本 | 首次查询 | 热查询 P95 | 重启后首次查询 | 热查询后 RSS | 进程峰值 |
|---|---:|---:|---:|---:|---:|
| `ea4bce8` | 681 ms | 2.10 ms | 108 ms | 81.9 MiB | 97.6 MiB |
| SDK 反射改动 | 856 ms | 2.24 ms | 151 ms | 81.8 MiB | 97.7 MiB |

再用带相同样例的常驻工程目录仅执行首个 `sample.Pipeline.batch` 请求，每版交替运行八轮。结果摘要相同，旧版和新版的首次查询中位数分别为 700 和 709 ms，重启后分别为 102 和 99 ms。两种测量的波动明显。首次查询包含构建 SDK 调用索引，不能当成空启动耗时。

随后以反射修正后的版本为基准，交替运行八轮，命令和样本同上。新版并行解压归档，把方法名和描述符集中存储，每条调用记录从 20 字节减至 16 字节。七个请求的结果摘要逐一相同。

| 版本 | 首次查询 | 热查询 P95 | 重启后首次查询 | 热查询后 RSS | 进程峰值 | 重启后 RSS | 缓存大小 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 仅反射改动 | 691 ms | 2.27 ms | 102 ms | 81.8 MiB | 97.7 MiB | 80.7 MiB | 19.1 MiB |
| 并行读取和紧凑记录 | 516 ms | 2.33 ms | 89 ms | 83.0 MiB | 94.3 MiB | 74.0 MiB | 18.8 MiB |

单独测 `sample.Pipeline.batch` 的八轮中，首次查询耗时中位数从 678 ms 降到 540 ms，总 CPU 时间从 665 ms 增至 705 ms。重启首次查询中位数从 116 ms 变为 120 ms。两次测量都观察到冷查询耗时和峰值内存下降。首次建表后常驻内存仍增加约 1.2 MiB，重启时延变化方向不一致。

### JDK 8 源码附件和短名称

以 `9839348` 为基准，加入 SDK 纯源码调用方和候选筛选后，在同一台机器用上面的 `--sdk --rounds 20` 命令交替跑六轮。表中为中位数。`String.trim` 的入向调用增加了源码附件里的声明，另外六项响应摘要未变。缓存大小只统计磁盘上的 SDK 调用图。

| 版本 | 首次查询 | 热查询 P95 | 重启后首次查询 | 热查询后 RSS | 进程峰值 | 重启后 RSS | 缓存大小 |
|---|---:|---:|---:|---:|---:|---:|---:|
| `9839348` | 567 ms | 2.06 ms | 97 ms | 81.2 MiB | 92.4 MiB | 72.5 MiB | 18.8 MiB |
| 包含源码附件调用方 | 500 ms | 2.19 ms | 83 ms | 83.9 MiB | 94.6 MiB | 77.6 MiB | 18.8 MiB |

单独测同一工程的 `sample.Pipeline.batch`，交替八轮。首次查询从 542 ms 变为 492 ms，重启后从 85 ms 变为 111 ms。重启读数波动较大，两项实验的变化方向不同。源码附件的增量索引保留在内存中，热查询后 RSS 和峰值均有增加。

### JDK 8 大型 SDK 入向调用

`python3 benchmarks/call_hierarchy.py --bin target/release/rivo --sdk-pages --rounds 10` 在极小工程先查 `Optional.orElse`，再查[分页样本](../tools/compat/calls/sdk_pages.py)的 7 个方法首页。以支持条件分支源码解析的同一版本为基础，仅改变是否持久化源码候选和调用结果。两种构建各运行四次，交替顺序，取中位数。合计值为同一进程中每个方法第一次查询的耗时之和。首个请求包含运行时调用图的加载或构建。

| 源码结果缓存 | 空缓存合计 | 重启合计 | 重启首个请求 | 重启后首次查 `println(String)` | 轮换 P95 | 重启后 RSS |
|---|---:|---:|---:|---:|---:|---:|
| 仅进程内 | 3,993 ms | 3,547 ms | 261 ms | 1,553 ms | 18.6 ms | 102.4 MiB |
| 写入磁盘 | 3,719 ms | 402 ms | 126 ms | 12.6 ms | 15.1 ms | 86.0 MiB |

两种构建在 8 个请求上的响应摘要相同。源码结果文件为 67,338 字节。两者初次运行的常驻内存均约 108 MiB。冷启动时仍需要解析源码，例如 `println(String)` 的首次查询中位数为 1,354 ms。重启收益取决于归档版本一致、命中已有请求和缓存可用。空缓存耗时差异受本机负载影响，不能据此推断冷启动因持久化而加速。

### 方法歧义候选

[歧义候选基准](../benchmarks/call_candidates.py)用 `python3 benchmarks/call_candidates.py --bin target/release/rivo --rounds 20` 在同一 JDK 8 上执行六轮。每轮验证七个查询的工程候选集合和完整响应摘要，预热后采集 140 次 MCP 往返。首次裸名称 `planqe` 查询包含归档成员索引，耗时中位数 257 ms。预热后各轮 P50 和 P95 的中位数分别为 0.33 和 1.37 ms，热查询后 RSS 中位数 47.2 MiB。这组请求只查入口，不展开调用树。

## 其他基准

* [二进制依赖检查](../benchmarks/binary_checks.py)、[快速文档](../benchmarks/quick_documentation.py)、[受检异常](../crates/java/examples/checked_calls.rs)分别验证字节码、JDK 文档和调用筛选。
* [符号搜索](../benchmarks/symbols.py)、[调用层次](../benchmarks/call_hierarchy.py)在计时之外还校验结果。短名称查询要包含重复调用、SDK 成员和歧义候选。
* [Maven](../benchmarks/maven.py)、[Gradle](../benchmarks/gradle.py)、[若依](../benchmarks/ruoyi.py)、[JFR](../benchmarks/profiling.py)使用各自的项目模型和外部工具。复测前请查看对应脚本的 `--help`，不要在未受信工程里运行构建。
