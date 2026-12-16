# 变更影响和选择性测试

使用增强模式在代码修改前查找符号的依赖，也可在修改后按文件或 Git 工作区计算。分析工具只读。传入文件时会把文件中所有非局部声明作为起点。指定符号签名可区分重载。没有选择器时读取 Git 暂存、未暂存和未跟踪路径。

```sh
rivo --root /path/to/spring-petclinic --enhanced call analyze_impact \
  '{"symbolFqn":"org.springframework.samples.petclinic.owner.Owner.getPet(Integer)"}'
rivo --root /path/to/RuoYi --enhanced call find_affected_tests \
  '{"filePaths":["ruoyi-system/src/main/resources/mapper/system/SysUserMapper.xml"]}'
```

analyze_impact 列出反向引用、模块、受影响的 HTTP 入口和测试方法。find_affected_tests 按测试分页，每条结果保留从变更到测试的一条最短路径。truncated 表示到达节点或深度限制，nextOffset 用于输出分页。默认深度为 8，节点上限为 1000，可调至 32 和 5000。

静态引用可能遗漏反射、动态代理、依赖配置生成的绑定、继承的测试以及已删除声明。对没有相应源码的变更请检查 warnings，对解析有歧义的引用请检查 ambiguousReferences。XML 选择器会匹配该命名空间下文件中的语句，同名重载会产生多个候选。

## 运行选择集

在可信工程中显式启用开发模式。运行前可先用 find_affected_tests 复核同一选择器。

```sh
rivo --root /path/to/project --enhanced --profile development call run_affected_tests \
  '{"filePaths":["src/main/java/demo/Prices.java"],"maxTests":20,"timeout":240000}'
```

按模块使用 Maven Surefire 或 Gradle test 的方法选择器，普通工程需要 lib 目录含 JUnit Platform Console 独立包及依赖。每次调用最多 32 个模块和 200 个测试方法，默认最多 50 个方法。分析达到截断上限时拒绝运行。空选择会返回 noTests。

只统计本次创建或更新的 JUnit XML。Maven 默认报告目录为 target/surefire-reports，Gradle 为 build/test-results/test。failed 表示进程失败或报告有失败。incomplete 表示有跳过、缺失、额外用例或没有已执行的用例。passed 表示已核验当前选择集。自定义测试任务、报告路径、动态用例名称、同名重载测试和非标准运行器可能需要项目自己的构建命令。执行项目脚本会触发其声明的前置任务，外部并发构建可能影响共享报告目录。

## 验证

将 JAVA_HOME 指向 JDK 8，Gradle 9 构建宿主可通过 RIVO_TOOLS_JAVA_HOME 选择 JDK 21。以下脚本会在独立临时目录运行通过用例和故意失败的对照用例。PetClinic 使用其自身要求的 JDK。

```sh
python3 -m tests.analysis.affected --junit /path/to/junit-platform-console-standalone-1.14.4.jar
python3 -m tests.analysis.affected --petclinic /path/to/spring-petclinic
```

## 定位编译和运行失败

传入 log 文本或工程内 filePath，二选一，最多 1 MiB。校验行号时使用当前项目的源文件。若日志来自其他版本，请先切换至相应源码。诊断不会运行工程。当前可识别 Maven、javac、Kotlin 编译错误，以及 JVM 异常的第一条主因链。仅有构建状态而缺少位置时 primary 为空。

```sh
rivo --root /path/to/project --enhanced call diagnose_failure \
  '{"filePath":"build/errors.log","limit":40}'
```

compiler 返回 diagnostics 和类别。exception 从最深层原因开始返回本地堆栈帧，跳过附加异常，保留外部或无法解析的帧数。无法确定的方法不会按文件名猜测。返回值不包含日志原文、异常消息、系统属性或标准输出。

## 一次验证多个阶段

validate_changes 采用与 analyze_impact 相同的选择器。默认检查源文件、列出静态问题并计算受影响测试，检查包含所选符号的整个文件。issues 优先展示错误，默认最多 100 条。未能解析的文件列在 unexamined。普通文本和日志缺少语法检查器，也列入这一项。单独验证此类文件会返回 incomplete。构建和测试仅在显式请求并且权限足够时执行。

```sh
rivo --root /path/to/project --profile development --enhanced call validate_changes \
  '{"symbolFqn":"demo.Prices.price()","build":true,"runTests":true,"timeout":300000}'
```

若启用了白名单，需要同时允许 validate_changes 和所请求的 build_project、run_affected_tests。使用只读模式时不可传 build 和 runTests。编译失败会阻止后续测试，未执行的计划阶段会返回 blocked。空变更集返回 noChanges，未能分析全部文件或请求测试但无对应测试时返回 incomplete。

按文件路径或 Git 变更选取时，Rivo 会核对指定的 Java、Kotlin 文件内容，即使系统尚未送达编辑通知。validate_changes 用同一份源码快照选择测试、执行静态检查，并在检查与执行各阶段后以所选文件的内容散列核对版本。若文件被修改，整体结果为 stale 并附带 changedDuringValidation。此保护只覆盖选择器命中的文件，其他模块和未选中的配置文件仍可能变化。
