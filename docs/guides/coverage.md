# JVM 覆盖率

Rivo 在受信任的工程中启动实际应用或测试，随后解析覆盖率报告。指定执行次数时使用 JetBrains Coverage Agent 的 .ic 文件，普通行覆盖率使用 JaCoCo 的执行数据与 XML 计数。两个模式的可执行行判定可能不同，例如 Java 方法的右花括号。AI 比较两次运行时应保持采集模式一致。

使用 `collectHitCounts=true` 时，未进入的方法仍会贡献分支总数。JetBrains 的报告把未执行行的跳转和 switch 分支写在单独的数据段。switch 的 default 路径影响行是否为部分覆盖，不计入显式 case 数量。[Choices.java](../../tests/fixtures/jvm/Choices.java) 的两个 switch 各有两个键，另有一个 if。执行 main 后命中 6 个分支中的 2 个，第 5 行命中两次且只部分覆盖。JaCoCo 使用自己的计数规则。

## 一次性准备

安装 JDK，设置 JAVA_HOME。执行以下命令从 Maven Central 安装固定版本的可选工具，并检查 SHA-256。服务本身不会下载这些工具。

```sh
python3 tools/setup/artifacts.py coverage jacoco-agent jacoco-cli
python3 tools/setup/artifacts.py --check coverage jacoco-agent jacoco-cli
```

版本、路径和允许的环境变量见 [清单](../../crates/toolchain/artifacts.json)。显式指定环境变量会信任该路径的文件，务必由部署者验证。构建和运行项目会执行工程代码。先审查工程，再选择 development 或 autonomous 权限。

## 启动与查询

通过 get_run_configurations 确认已保存的名称或文件中的可运行位置。以下示例假定已经配置名为 Trial 的 Java 应用。

```sh
rivo --profile development call coverage_run_configuration '{"configurationName":"Trial","collectHitCounts":true,"packageNames":["demo"]}'
rivo call coverage_get_status '{"runId":"替换为实际返回的 ID"}'
rivo call coverage_get_file '{"runId":"替换为实际返回的 ID","filePath":"src/demo/Trial.java"}'
rivo call coverage_get_stats '{"runId":"替换为实际返回的 ID","packageNames":["demo"],"classNames":["demo.Trial"]}'
```

* 通过文件启动时同时传 filePath 和 1 起始行号 line，省略 configurationName。传 classNames 和 packageNames 时取并集。统计查询额外接受 filePaths 数组。
* 加载超过 coverageLoadTimeout 毫秒会返回 pending。等待服务完成后再取报告。timeout 是进程退出等待时间。需要在响应返回后继续运行长进程时，使用常驻的 MCP 服务，单次 CLI 退出会结束仍在运行的子进程。
* coverage_get_file 的 full、partial 和 none 列出可执行行。精确模式额外返回 hits，相邻且命中次数相同的连续行会合并。没有命中数据的行不能视作被测过。
* 启用 `collectHitCounts` 并过滤类或包时，过滤范围外的 Java 文件在编译产物有行号表时也能列出未采集行。只查询文件会看到这些行，它们不会影响统计。未采集的代码即使实际运行过也没有命中记录。JaCoCo 模式对范围外的文件返回空行集。
* 没有匹配的类时，汇总结果在 `error` 说明未生成统计。文件查询仅支持 Java、Kotlin 和 Kotlin 脚本。普通文本会返回错误。
* 报告按项目路径隔离，最多保留 16 项或约 512 MiB，单份文件上限 128 MiB。报告依据采集时源码和编译产物计算。源码变更后重新采集，再依据行号做修改。

## 验收范围

```sh
cargo test -p rivo-engine --test debugger coverage::
```

测试在工具齐备时运行真实 JDK，包含文件与配置两种入口、重开服务查询、未加载的类、进程等待超时和轮询。对照工程的源码位于 [Trial.java](../../tests/fixtures/jvm/Trial.java)。目前不解析 .ic 的按测试跟踪或额外源码映射段。存在同名类的模块、Kotlin 内联及生成代码的映射仍有局限。
