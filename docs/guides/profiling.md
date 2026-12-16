# JVM 性能分析

增强模式提供两个工具。已有 JFR 录制时，直接用只读模式分析。需要测量程序时，选择受信工程中的应用运行配置或源码入口。两种用法都返回 CPU、对象分配、GC 和线程等待的统计结果。

## 读取已有录制

```sh
rivo --root . --enhanced call analyze_flight_recording \
  '{"filePath":"measurements/baseline.jfr","projectOnly":true,"limit":10}'
```

只读取项目内的普通文件。Rust 根据每个数据块的结构和常量池解析 JFR 2.0 和 2.1，支持多块和串接录制。无需安装 Java。只分析已经结束录制或通过 JVM 转储并关闭的文件。遇到无法识别的版本、未写完的数据、错误的长度或无效的引用会返回错误。缺失的栈或方法不能用于源码定位。

## 运行并分析应用

```sh
rivo --root . --enhanced --profile development call profile_run_configuration \
  '{"configurationName":"Local","projectOnly":true,"timeout":120000}'
rivo --root . --enhanced --profile development call profile_run_configuration \
  '{"filePath":"src/main/java/example/Main.java","line":8,"programArguments":"demo"}'
```

支持直接运行的 JVM 应用，包括 Maven 和已导入 Gradle 源集中的主类。复用运行工具的选项和启动流程。程序应在时限内退出，非零退出码也会随可用的录制结果返回。默认时限为 120 秒，包含构建、执行与解析。超时会终止所启动的任务。常驻应用可通过外部工具先导出文件，再使用只读分析。暂不向已运行进程附加采样器，也不向构建任务和测试进程注入录制参数。

录制使用 JVM 自带的 profile 设置和 32 MiB 滚动保留上限，超出后可能只包含最近一段时间。项目需使用支持 JFR 的 JDK，例如含 JFR 回移的 OpenJDK 8u262 及后续发行版。JDK 8 的 HotSpot 在没有显式覆盖时加入 -XX:+UnlockDiagnosticVMOptions 和 -XX:+DebugNonSafepoints，以便获得优化代码中的行号。这可能影响运行开销。采样配置和硬件负载都会影响样本数量。

JFR 本身可能包含路径、系统属性、环境变量和命令行。Rivo 运行时把录制放在临时目录，在 Unix 上设置 0700 权限，正常结束时清理。结果不附带原始录制、程序输出、线程名或环境变量。直接读取的已有文件由用户保管。录制操作仅对可信工程开放，程序和构建脚本以当前系统用户身份执行。

## 如何读报告

* recording 给出格式版本、块数、文件字节数及各块时长之和。拼接含相同时间段的录制会重复统计。
* cpu.hotspots 按 selfSamples、totalSamples 降序排列，前者只计栈顶，后者包括下游调用。同一采样的递归帧只计一次。javaSamples 和 nativeSamples 按事件类型分开，load 为 CPU 负载样本的算术平均。可用栈少于 10 个时会给出提示。采样次数不能直接换算为方法耗时。
* allocations 按对象类型和方法列出分配。weightedBytes 为加权样本估计。tlabBytes 是线程新分配缓冲区的容量，refillObjectBytes 是触发补充缓冲区的对象大小，outsideTlabBytes 是缓冲区外分配的对象大小。JDK 8 通常只有后面三类。不同口径可能重叠，不应直接相加，也不能由分配量推断存活堆大小。
* gc 区分整个回收过程的 durationNanos、暂停总量 pauseNanos 和最长单次暂停 longestPauseNanos。contention 分开统计进入监视器、等待和线程停放。多线程的等待可以重叠。
* limit 限制每张排行的行数，范围 1 到 50。projectOnly 默认为 false。开启后方法排行仅保留能唯一对应项目类型的项。分配和阻塞归给栈中第一个匹配的方法。全局统计和分配类型列表不受筛选影响。行号为录制中该方法的常见行号，使用与运行时相同的源码版本核对。生成代码、多版本类、动态代理或缺失调试信息可能无法对应源码。

单文件最多 512 MiB、256 块，单块最多 64 MiB。元数据、常量池、栈深、方法数和累计处理的栈帧均有上限。超过限制时请导出较短的录制。
