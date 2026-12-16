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

## 工程和调用开销

使用 [测试策略](TEST_STRATEGY.md) 指定的工程版本。在样本所在目录的上级运行时，把下列路径替换为实际检出位置。检查 Java 8 工程时将 `JAVA_HOME` 指向 JDK 8，独立设置 `RIVO_TOOLS_JAVA_HOME`。检查 Spring Framework 样本时使用 JDK 25。

```sh
python3 benchmarks/diagnostics.py fixtures/RuoYi-Java8 --files 266
python3 benchmarks/inspections.py fixtures/RuoYi-Java8 --files 266 --batch 80
python3 benchmarks/call_hierarchy.py --sdk --rounds 20 --max-p95-ms 30
python3 benchmarks/inspections.py fixtures/spring-framework --files 9302 --batch 80 --rounds 3
```

整批检查通过 MCP 调用 `lint_files`。冷、暖两轮都新建进程。暖轮使用冷轮写入的磁盘缓存，仍需解析控制流并生成诊断。用 `--compare-bin /path/to/previous/rivo` 交替测量两个版本时，驱动会校验逐文件响应是否相同。诊断规则发生变化时，先用 `--report` 分别保存并核对差异。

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

## 其他基准

* [二进制依赖检查](../benchmarks/binary_checks.py)、[快速文档](../benchmarks/quick_documentation.py)、[受检异常](../crates/java/examples/checked_calls.rs)分别验证字节码、JDK 文档和调用筛选。
* [符号搜索](../benchmarks/symbols.py)、[调用层次](../benchmarks/call_hierarchy.py)在计时之外还校验结果。短名称查询要包含重复调用、SDK 成员和歧义候选。
* [Maven](../benchmarks/maven.py)、[Gradle](../benchmarks/gradle.py)、[若依](../benchmarks/ruoyi.py)、[JFR](../benchmarks/profiling.py)使用各自的项目模型和外部工具。复测前请查看对应脚本的 `--help`，不要在未受信工程里运行构建。
