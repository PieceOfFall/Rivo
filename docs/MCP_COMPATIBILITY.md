# MCP 兼容基线

## 如何确认当前目标

2026-12-15 在 Linux x86_64 上使用 JetBrains 官方发布的 IntelliJ IDEA 2026.3.1，构建号 263.8311.190。使用独立的用户目录和最小 Java 工程启动 mcpServer，显式传入 --project、--allowed-tools=* 和 --invocation-mode=direct。通过 Python MCP SDK 1.30.0 连接本机 SSE，初始化返回 IntelliJ IDEA MCP Server 2026.3.1，tools/list 公开 91 个工具。插件安装、版本和启用状态会改变列表。

[协议结构](../crates/engine/protocol/idea/2026.3.1.json) 只含版本、工具名、输入与输出结构和 MCP 注解，不保留工具说明或实际数据。维护者可用 [采集脚本](../tools/compat/capture.py) 对已授权的本地参考实例生成副本，逐项审查变化。

```sh
python tools/compat/capture.py "$PORT" /tmp/idea-contract.json
diff -u crates/engine/protocol/idea/2026.3.1.json /tmp/idea-contract.json
cargo test --test contract
```

采集脚本只读取协议结构。测试另有相同 Java 工程的返回值对照，包括列范围、截断、调用次数、树路径和文档。运行 Rivo 无需安装 IDEA。

## 版本差异

* [帮助页](https://www.jetbrains.com/help/idea/mcp-server.html) 列出 58 个名称，其中 54 个也出现在实机工具列表。有 37 个实机工具未在该页列出，涉及 JVM 调试、覆盖率、变更列表和数据交换等能力。
* 帮助页独有 skill_search、validate_inspection_kts、xdebug_set_breakpoint、xdebug_remove_breakpoint。兼容模式跟随实机接口，增强模式已注册这四个入口。实机的对应调试接口为复数形式。
* 实机 read_file 的参数为 file_path、offset、limit、projectPath。增强模式还提供行列、偏移和缩进范围。行列均从 1 开始，列按照 UTF-16 单元计算，结束列不包含在结果中。
* 首版排除两项窗口操作 open_file_in_editor 和 get_all_open_file_paths。其余 89 项作为检查范围。受信任的执行类操作需要相应权限，工具列表会随授权和运行环境变化。
* 单工程调用可以省略 projectPath，多工程建议始终传入绝对路径。默认权限只读。通过 execute_tool 调用也会检查同一套参数和权限。

## 如何判断支持情况

运行 `rivo --profile autonomous tools` 可以查看本机构建中注册的兼容工具及其参数。该命令只打印列表。加入 `--enhanced` 可以查看扩展项。严格模式在完整授权下须与 89 项非界面工具的名称集合完全相等。协议测试会逐项比对输入结构，排除自然语言描述。返回结构、真实工程行为、外部服务集成和性能仍需独立验证。当前覆盖程度见 [进度](PROGRESS.md)。

### 结构化返回

非窗口范围的 74 项声明 outputSchema，其余 15 项由 MCP 文本或通用结果表示。严格模式使用相应输出声明和协议提示。提示只用于客户端展示，Rivo 不会根据提示绕过工程授权。调试构建按本版本出现的 JSON Schema 字段检查返回值。发布版避免在服务端对每个结果重复解析，消费端仍可用 SDK 检查。

安装 Python mcp 1.30.0 后，运行 `python3 -m tests.protocol.strict_client target/debug/rivo`，用独立客户端对比 89 个工具的输入、输出及注解，并在临时项目中验证常用查询的结构化结果。这个测试按完整权限启动隔离的示例工程，不执行终端命令。

## Java 8 行为对照

[样例生成器](../tools/compat/sample.py) 建立独立 Git 工程，包括 Java 8 SDK、重载、接口、Javadoc、运行配置、Unicode 文本和 CSV。[对比脚本](../tools/compat/compare.py) 用同一组参数调用本机参考实例的 SSE 和 Rivo 的 stdio。只有合成工程可用于此检查，参考实例与 Rivo 均应使用相同的 JDK 8。目录参数使用新路径，在 IDEA 里注册与 --sdk 同名的 Java 8 SDK 并打开生成的工程，等待索引完成，再使用其直接调用模式的 MCP 端口。

```sh
python tools/compat/sample.py /tmp/rivo-java8 --sdk temurin8
python tools/compat/compare.py /tmp/rivo-java8 /tmp/rivo-diff --port "$PORT"
python tools/compat/compare.py /tmp/rivo-java8 /tmp/rivo-diff
```

增加 --edges 并在新的结果目录运行，可以单独对照 123 次边界调用。包括位置越界、目录过滤、正则方言、空结果、构造器、调用树分页、CSV 格式和错误提示。重放时使用相同的 --edges 设置。

首次运行需要参考服务器，重放使用原目录和已捕获的请求。可指定 --binary 选择二进制。比较器优先读取 structuredContent，否则比较文本。区分客户端失败、成功与失败方向、错误信息、搜索条目顺序、服务生成的句柄、嵌套 JSON 文本格式和其他内容差异。顺序比较保留重复条目和分页字段。所有差异写入 differences.json，任意差异都会让 --check 返回非零。对照结果含本机路径，保存在工作树外。

基础集包含 21 个工具的 74 次只读调用。计数按请求统计，不能推算 89 项工具的整体兼容率。冷启动超时保留在原报告里，预热后的捕获另存为新的对照目录。

当前 Java 8 样例在参考工程索引完成后重放的结果如下。两个样例工程的根路径会先统一。标识符差异包括会话内的变更列表、导入句柄和运行日志路径。

| 样例 | 成功结果相同 | 报错相同 | 仅顺序不同 | 仅生成值不同 | 参考超时 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 常规 74 次 | 58 | 7 | 6 | 3 | 0 |
| 边界 123 次 | 84 | 37 | 0 | 2 | 0 |
| 构建与启动 134 次 | 101 | 28 | 0 | 5 | 0 |
| 编辑 99 次 | 70 | 29 | 0 | 0 | 0 |
| Java 调试 111 次 | 45 | 25 | 0 | 41 | 0 |
| Java 求值 93 次 | 62 | 1 | 0 | 30 | 0 |
| 目录顺序 19 次 | 19 | 0 | 0 | 0 | 0 |
| 符号搜索 197 次 | 164 | 0 | 31 | 0 | 2 |
| 符号排序 83 次 | 77 | 0 | 5 | 0 | 1 |
| Java 控制流诊断 62 次 | 62 | 0 | 0 | 0 | 0 |
| Java 类型与声明 84 次 | 84 | 0 | 0 | 0 | 0 |
| Java 受检异常 190 次 | 190 | 0 | 0 | 0 | 0 |
| JAR 编译依赖 60 次 | 60 | 0 | 0 | 0 | 0 |
| JAR 文档 38 次 | 38 | 0 | 0 | 0 | 0 |
| JDK 文档 56 次 | 56 | 0 | 0 | 0 | 0 |

合计 1,423 次调用，1,170 次成功响应和 127 次错误响应直接吻合。其余 126 次仍按差异报告。三次参考超时中两次条目集合相同，一次缺少一个字段。这里统计的是十五组固定请求。第三方插件、数据库、复杂工程与其他虚拟机上的行为仍需单独验证。

### Java 控制流诊断

用 JDK 8 工程分别调用 56 次 get_file_problems 和 6 次 lint_files，设置 errorsOnly 或 min_severity 仅返回错误。核对[样例](../tools/compat/diagnostic_cases.py)的文件、描述、源码行、UTF-16 列、次序以及批量结果中的空文件处理。先生成工程，在隔离的参考实例打开并完成索引后采集。第三行可以离线重放。

```sh
python tools/compat/sample.py /tmp/rivo-flow --sdk temurin8 --diagnostics
python tools/compat/compare.py /tmp/rivo-flow /tmp/rivo-flow-results --diagnostics --port "$PORT"
python tools/compat/compare.py /tmp/rivo-flow /tmp/rivo-flow-results --diagnostics
```

[Rust 检查器](../crates/inspect/src/flow)在方法或构造器内跟踪返回、跳转目标、异常分支、局部赋值、final 和部分捕获。遇到嵌套过深、控制流复杂或缺少类型信息的代码可能漏报。匿名类的方法独立分析。断言、完整常量折叠、模式变量和复杂泛型仍需编译器确认。

### Java 类型与声明

使用[第二组文件](../tools/compat/type_cases.py)分别对照 76 次 get_file_problems 和 8 次 lint_files。覆盖同名方法和构造器、匿名类与局部类作用域、泛型擦除、数组维度与协变、常量窄化转换、装箱及报错位置。按上节相同的方式在参考服务中打开新工程后执行采集。

```sh
python tools/compat/sample.py /tmp/rivo-types --sdk temurin8 --types
python tools/compat/compare.py /tmp/rivo-types /tmp/rivo-types-results --types --port "$PORT"
python tools/compat/compare.py /tmp/rivo-types /tmp/rivo-types-results --types
```

样本以 Java 8 的语义为准。更多边界见[编译器与实际工程验证](TEST_STRATEGY.md#java-诊断与编译器对照)。不同 SDK 的语言特性限制、编译器错误码与 IDEA 的诊断文字分别核对。

### Java 受检异常

[异常样例](../tools/compat/exception_cases.py)覆盖 172 次 get_file_problems 和 18 次 lint_files。以 JDK 8 配置的空白参考工程为起点，用下面的命令生成工程、采集和重放。生成工程后先用参考实例打开并等索引完成。

```sh
python tools/compat/sample.py /tmp/rivo-exceptions --sdk temurin8 --exceptions
python tools/compat/compare.py /tmp/rivo-exceptions /tmp/rivo-exceptions-results --exceptions --port "$PORT"
python tools/compat/compare.py /tmp/rivo-exceptions /tmp/rivo-exceptions-results --exceptions
```

[类型解析器](../crates/java/src/resolve/exceptions)按选中的重载和模块版本读取源码或 [Java SE 签名](../crates/java-se/data/README.md)中的异常声明。检查 [try、catch 和 finally](../crates/inspect/src/exceptions) 时，资源关闭、重抛和各个延迟执行的函数体单独判断。存在未解析的调用时，检查器可能无法证明某个捕获分支不可达。缺失的依赖、动态生成的类型、复杂泛型约束和没有唯一目标的函数式调用仍需编译器核实。实时检查不会运行用户代码或启动 JVM。

get_file_problems、lint_files 和增强工具 validate_changes 可读 [Java 编译依赖](../crates/classpath/src/checks)。普通工程取模块 lib 与 libs 内的归档。Maven 看本地仓库和模块生效的依赖范围。IDEA 使用 iml 的库和导出关系。Gradle 需要先由受信用户同步，使用 compile 或 testCompile。只有二进制的 JAR 也能参与重载、泛型与异常判断。每个文件最多补入 96 个类、12 MiB 原始内容和 65,536 个符号，单类上限 2 MiB。直接目录下的 class、嵌套归档、多版本变体、部分隐式依赖、未同步的动态 Gradle 工程和缺失的制品仍可能使结果不完整。异常检查不会为未解析的库凭空补出异常类型。可用[类路径测试](../tests/projects/binary_diagnostics.py)复核不同依赖范围。

### 只有字节码的 Java 8 依赖

[测试库](../tools/compat/binary_cases.py)用公开源码即席编译，只把主版本号 52 的 class 文件放进参考工程的模块库。JAVA_HOME 指向 JDK 8。生成临时工程后，在参考实例里等索引完成再运行采集命令，最后两条可以单独执行。

```sh
python tools/compat/sample.py /tmp/rivo-jar --sdk temurin8 --jar
python tools/compat/compare.py /tmp/rivo-jar /tmp/rivo-jar-results --jar --port "$PORT"
python tools/compat/compare.py /tmp/rivo-jar /tmp/rivo-jar-results --jar --check
python tools/compat/check_diagnostics.py --jar
```

54 次 get_file_problems 与 6 次 lint_files 对照异常处理、泛型、嵌套类、重载、资源关闭、重写、Lambda、方法引用和返回值类型。与 IDEA 2026.3.1 实机响应逐项比较，36f59e5 有 27 次相同，加入二进制检查后 60 次全部相同，包含文件路径、行列位置、描述和批量次序。另用 javac 独立编译每个文件，8、21 和 25 三次都确认 30 个错误文件及 24 个正常文件。该组仅覆盖有声明的本地依赖，并不验证依赖缺失时的全部错误。

### Java 8 二进制库文档

[固定请求](../tools/compat/navigation/library_docs.py)基于同一 Java 8 库，单独建立项目和采集目录。JAVA_HOME 应指向用来生成 JAR 的 JDK 8。编译器版本可能影响 InnerClasses 中的先后顺序和合成参数。

```sh
python tools/compat/sample.py /tmp/rivo-library --sdk temurin8 --library-docs
python tools/compat/compare.py /tmp/rivo-library /tmp/rivo-library-results --library-docs --port "$PORT"
python tools/compat/compare.py /tmp/rivo-library /tmp/rivo-library-results --library-docs --check
```

38 次 get_symbol_info 覆盖类、构造器、内部类、继承方法、静态导入、方法引用、重载、可变参数、泛型及异常。对照包含声明文件、行号、两行摘录及 Markdown。存在多个候选的静态导入也保留在内。JDK 8u514 上，d7b1f59 有 1 条回应相同，加入[二进制声明视图](../crates/classpath/src/compiled)后为 38 条。

严格和增强模式都按 Java 调用方编译依赖查找。匹配了源码附件时可显示源码中的说明。没有匹配附件时，声明行号指向外部类的声明视图，可能与 read_file 的完整反编译文本行号不同。参数名先取 MethodParameters，再考虑入口处的局部变量名，缺少时按类型给出建议名。只对部分无分支且不会被重写的方法推断注解。继承说明目前从所选 JDK 的直接父类型源码中按签名提取。注解、枚举、记录类、合成构造器、复杂继承、缺失类文件及反编译器的私有命名规则仍可能造成差异。

### Java 8 类文件注解与常量

三组[编译依赖文档查询](../tools/compat/navigation)均使用 Temurin 8u514 和 IDEA 2026.3.1。逐项比较 `get_symbol_info` 的整个返回值，包括相对归档路径、声明行号、类型注解的位置、换行和 Markdown 链接。

| 工程 | 请求数 | `53d0abe` 完整匹配 | 加入注解与常量后 |
| --- | ---: | ---: | ---: |
| `--annotation-docs` | 41 | 1 | 41 |
| `--metadata-docs` | 30 | 0 | 30 |
| `--hidden-contract-docs` | 30 | 0 | 30 |

后两组使用相同的调用方、数值方法和自定义注解。最后一组额外提供没有 `@Documented` 的 JetBrains Contract 测试声明，参考端会隐藏两次数值方法和一次构造器的推断注解。显式声明的其他注解仍然可见。原有 38 次普通依赖查询和 56 次标准库查询也全部相同。更复杂的字节码、模块缺失、注解继承、编译器生成的桥接方法和运行时表达式不在这批证据的范围内。

### Java 8 标准库文档

将 JAVA_HOME 与 PATH 指向带有源码的 Temurin 8。生成[示例工程](../tools/compat/navigation/sdk_docs.py)后，在 IDEA 2026.3.1 为该工程选择同一 JDK 并等索引完成。采集和重放须使用相同的工作目录及 JDK 路径，源码归档的相对位置也参与比较。

```sh
python tools/compat/sample.py /tmp/rivo-sdk --sdk temurin8 --sdk-docs
python tools/compat/compare.py /tmp/rivo-sdk /tmp/rivo-sdk-results --sdk-docs --port "$PORT"
python tools/compat/compare.py /tmp/rivo-sdk /tmp/rivo-sdk-results --sdk-docs --check
```

56 次 get_symbol_info 涵盖包内导入、泛型、嵌套接口、继承、静态导入、重载、构造器、字段接收者和方法引用。其中 53 次返回声明，另外两次查询局部变量，一次查询有多个重载的静态导入。JDK 8u514 的完整响应从 8410ad3 的 2 条相同增加到 56 条。声明行指向当前 SDK 的 src.zip，可交给 read_file。构造器的声明位置指向类，文档按调用的构造器重载显示。

新 JDK 可用于 Java 8 目标，解析时会核对目标版本的公开声明。展示内容来自实际安装的 JDK，文字和行号随版本变化。部分参数与返回值带有[外部注解](../crates/java-se/data/annotations)，推断信息单独标识。未安装源码、跨版本的声明变更、复杂 HTML、自定义标签、继承文档和推断注解仍可能与 IDE 不同。完整结果对照只针对上述固定样例。

### 工程搜索

在新的索引目录中，分别打开下列两个临时项目。每次只运行与当前工程对应的一组。首次采集后，去掉端口参数即可重放。

```sh
python tools/compat/sample.py /tmp/rivo-dirs --sdk temurin8 --directories
python tools/compat/compare.py /tmp/rivo-dirs /tmp/rivo-dirs-diff --directories --port "$PORT"

python tools/compat/sample.py /tmp/rivo-symbols --sdk temurin8 --names
python tools/compat/compare.py /tmp/rivo-symbols /tmp/rivo-symbols-diff --names --port "$PORT"
```

[目录组](../tools/compat/directory_cases.py) 生成 19 个大小不同的目录，共 858 个名称。文件系统目录枚举和参考实例之前记录的文件名会影响次序。[符号组](../tools/compat/symbol_cases.py) 覆盖重载、覆写、限定名、空格、星号、数字和中英文缩写。H*C* 和 *H*C* 的参考调用在 10 秒中止并标注 more。两者各返回 11 个声明，和 Rivo 完整返回的集合相同。对照工具保留超时标记，不将它们算作吻合。

[排名组](../tools/compat/rank_cases.py) 另建 39 个 Java 文件，隔离相同方法名、常量、字段、大小写、驼峰缩写和多段星号。83 次固定查询中，5 次只有次序不同。另一次 `N*` 的参考查询在 10 秒后返回 11 个字段并提示截断。Rivo 返回 12 个，多出 ownerName。比较器将这一次保留为内容差异。搜索用法见[搜索说明](guides/search.md)。

[稳定性检查](../tools/compat/search_stability.py)在原对照目录另存多轮响应。不会替换首次结果，也不会把 Rivo 偶然符合其中一轮的次序算成基线吻合。使用上面的符号工程和独立的排名工程分别执行。离线检查时运行对应的 compare.py 后再执行同一条稳定性命令，省略端口。

```sh
python tools/compat/search_stability.py /tmp/rivo-symbols /tmp/rivo-symbols-diff --port "$PORT" --rounds 5 --indices 4 5 8 9 12 19 20 21 22 24 25 26 30 34 51 57 67 76 90 91 116 126 160 171 172 177 191 195 35 38 41 42 43 44 45 46 47

python tools/compat/sample.py /tmp/rivo-rank --sdk temurin8 --ranking
python tools/compat/compare.py /tmp/rivo-rank /tmp/rivo-rank-diff --ranking --port "$PORT"
python tools/compat/search_stability.py /tmp/rivo-rank /tmp/rivo-rank-diff --ranking --port "$PORT" --rounds 2
```

37 个符号请求中，参考服务有 16 个出现过不同次序，主要是同名重载。其余 21 个顺序稳定，其中 14 个与 Rivo 一致。排名组另外两轮复查中，有完整结果的 82 个请求每轮都相同。固定套件外又抽查 91 个组合，70 个一致，18 个次序不同，3 个参考超时。通配符、混合大小写和重载仍可能改变实际工程中的匹配与次序。

### 构建、启动和终端

在 Linux 临时目录执行以下对照。使用已登记的 JDK 8 生成第一条命令中的工程，在无其他工程的隔离参考实例打开它并等待完成索引。第二条命令通过本地 SSE 请求参考结果，再通过 stdio 在新工程里验证 Rivo。第三条命令只重放。不要使用真实工程。此套件会执行程序，反复改写样例 Value.java，创建进程和运行日志。

```sh
python tools/compat/sample.py /tmp/rivo-launch --execution --sdk temurin8
python tools/compat/compare.py /tmp/rivo-launch /tmp/rivo-launch-results --execution --port "$PORT"
python tools/compat/compare.py /tmp/rivo-launch /tmp/rivo-launch-results --execution
```

比较器核对 Java 文件集和文件内容，将 Rivo 临时副本的绝对根路径换算到参考根下。日志文件名由两边各自生成，单独归类。测试使用 development、--allow-shell 和本组工具的显式许可清单。只在受信环境运行，保留原始报告时应注意本机路径与命令输出。

* 严格模式 build_project 的 Java 问题按文档偏移返回行列，首行首列均为 0。增强模式从 1 起算。普通文件、目录与资源可以混选。原生 IDEA 模型直接把资源目录加到运行类路径，测试资源只加入测试。资源选择会验证文件可读性，不复制文件到构建输出目录。
* execute_run_configuration 接受已保存的名称或从 1 起的源码行号。能在类内部启动入口。严格模式按 10,000 个 UTF-16 单元计数，达到界限时追加 `<truncated>`。长输出或仍在运行的进程会有 fullOutputPath。日志保留上限为 64 MiB。增强模式可按会话读取和停止进程。
* Java 启动参数和严格模式的直接终端命令以双引号分组，保留单引号和空参数。使用 executeInShell 才开启 shell 解释。Linux 上进程的两路输出通过同一管道读取。终端超时会终止进程组，运行配置等待超时则让进程继续运行。
* 终端默认最多 2,000 行，maxLinesCount 必须大于 2。严格模式的 NONE 关闭行数截断，仍保留 65,536 个 UTF-16 单元的上限。为限制内存，终端只收集前 1 MiB，大输出按这部分执行行选择。启动失败时仅标识程序，省去可能含凭据的额外参数。命令自身打印的内容由程序决定。

### Java 调试

在一次性 JDK 8 工程中捕获两次真实暂停。使用隔离的参考实例，等待完成索引并确保没有外部断点。使用开发权限，样例会编译、启动、暂停和修改调试目标中的值。

```sh
python tools/compat/sample.py /tmp/rivo-debug --debug --sdk temurin8
python tools/compat/compare.py /tmp/rivo-debug /tmp/rivo-debug-results --debug --port "$PORT"
python tools/compat/compare.py /tmp/rivo-debug /tmp/rivo-debug-results --debug
```

[调试请求](../tools/compat/debug_cases.py) 覆盖断点、启动、栈、帧、路径、表达式、变量修改及逐行执行。比较前核对源码，保留异常信息和树形显示。仅生成值不同时另行计数，包括会话、断点、对象的编号及日志路径。单条响应里的同一对象必须重复使用同一编号。此比较不判断跨响应的对象身份。

同一调试工程可运行独立的表达式对照。测试包括构造、重载、原始类型转换、接口、数组与异常。部分调用会修改局部状态，务必使用样例工程。

```sh
python tools/compat/compare.py /tmp/rivo-debug /tmp/rivo-expressions-results --expressions --port "$PORT"
python tools/compat/compare.py /tmp/rivo-debug /tmp/rivo-expressions-results --expressions
```

### 文件编辑

用 --edits 选择文件创建、补丁、格式化、导入和重命名这组写入对照。需要新建一次性工程，首次捕获会修改工程下的 scratch 和 src/review。每次重放为 Rivo 新建一份未改动的副本。对照包含读回文件的内容。

```sh
python tools/compat/sample.py /tmp/rivo-edits --sdk temurin8
python tools/compat/compare.py /tmp/rivo-edits /tmp/rivo-edits-results --edits --port "$PORT"
python tools/compat/compare.py /tmp/rivo-edits /tmp/rivo-edits-results --edits
```

严格模式 create_new_file 成功时给出 `[success]`。没有指定 text 时保留现有文件内容。optimize_imports 在 Java 导入列表未变时保留既有间距，改动列表时分隔包、普通导入、静态导入和正文。普通 txt 和 log 文件可以参与混合请求，内容保持不变。

严格模式 apply_patch 支持带标记的补丁、成对 @@ 块和统一差异。input 优先于 patch。路径不存在、创建目标已存在和旧内容不匹配时，响应会列出失败操作。后续操作能看到已成功的改动。调用方需要检查已应用的操作数和总数，即使 isError 为 false 也可能只应用了部分。增强模式要求整个批次通过。

所有模式都先解析整个补丁并在内存中演算。语法错误、路径越界、有歧义的上下文和并发写入会阻止落盘。一处与参考实例的差异是，统一差异删除文件需要校验旧内容，遇到多个相同匹配也会要求补充上下文。补丁限 4 MiB、262,144 行、4,096 项操作，处理的原文和变更集分别限 128 MiB。

rename_refactoring 在 Java 中默认联动重载。可传 applyAutomaticRenamers=false 只跟随选定方法及覆盖链。目标筛选会分别报告片段位置、重复匹配、名称不符和序号越界。严格模式和增强模式的计数区别见[重命名指南](guides/refactoring.md#重命名)。

### 符号搜索与导航

严格模式的 `search_symbol` 先处理类模型，再处理符号模型。名称匹配、限定名、父类方法过滤和邻近度共同影响候选顺序。位置按文件和完整声明范围去重。达到页容量即可能出现 `more=true`，即使下一页没有其他位置。增强模式对外部库保留普通标识符的子串查询。

`analyze_calls` 可同时取得完整名和短名的候选。仅由短名得到的元素必须符合目标的名称比较才会被选中。编译类按其声明顺序和访问上限展开，按源码文件、所属类和参数擦除结果选择导航位置。若某一方法的源码签名已经改变，同一归档中的其他方法仍可能使用源码位置。编译器保存的参数名优先，缺少名字时再向匹配的源码方法取名。参见[导航行为与对照步骤](research/IDEA_NAVIGATION.md)。

### 调用树

analyze_calls 返回的构造器路径以类名表示，例如 `sample.Greeting()`。可将完整 treePath 传回下次查询，包括逗号后的空格。直接查询 Java 显式构造器时，兼容模式使用成员名，例如 `sample.Pipeline.Pipeline(sample.Handler)`。存在重载时建议传参数全名。增强模式也能直接查 `sample.Pipeline(Handler)`。入向查询会包含接口和实现相关的调用。在当前 IDEA 提供者中，查询实现方法时，同一个具体调用点可同时经实现和基方法计入次数。增强模式按实际绑定统计。find_usages 和修改操作继续基于源声明的精确绑定。

调用期间按需读取 SDK 和工程依赖的源码或类文件。JDK 8 使用 src.zip 和 jre/lib/rt.jar，现代 JDK 使用源文件和模块。兼容模式可展开 SDK 方法的调用方和实现。增强模式把 SDK 内部调用排除在工程使用点之外。每次只读查询最多补充 96 个类、12 MiB 原始输入和 65,536 个符号，接收者链最多扩展 5 轮。调用者候选最多检查 256 个关联声明与 8,192 个引用。大项目的长链、二进制泛型擦除、反射、编译期生成的方法和不可读依赖仍可能缺失，不能用空调用树作为删除代码的唯一依据。

[接收者样例](../tools/compat/calls/receivers.py)用 `--call-receivers` 建工程和对照。覆盖省略接收者、显式 `this`、`super`、外层实例、方法引用和多级继承。IDEA 兼容模式的 usages 是调用层次的匹配次数。同一处调用可能同时命中实现及接口声明。重构按源码位置处理。

[字段初始化](../tests/stdio/sdk_calls/initializers.rs)中的调用可以显示为字段路径。按返回的 `treePath` 查询时，工程字段会继续展开读写引用，SDK 字段仅在同一份源码附件的编译单元内查找。无法核对初始化调用次数或没有匹配的 SDK 源码时，保留字节码给出的构造器和类归属。

JDK 的类字面量及固定名称的 `Class.forName` 反射查找可以出现在入向树里。查询 `AutoCloseable.close()` 的实现时，RMI 存根的静态初始化器是可能的引用方。查找本身不会把目标方法变成出向调用。动态构造的类名、方法名、参数数组和跨分支取值仍可能无法确定。遇到 `java.lang` 与工程类型同名，即使输入完整签名，兼容模式仍可能与 IDEA 一样要求从歧义候选中选择。

[调用样例](../tools/compat/calls/methods.py)和[构造器样例](../tools/compat/calls/constructors.py)各用一个隔离目录。JAVA_HOME 指向带源码的 Temurin 8。用第一个项目采集 calls 和 call-paths，切换参考实例到第二个项目后再采集 call-constructors 和 call-resolution。离线重放时去掉端口参数。

```sh
python tools/compat/sample.py /tmp/rivo-calls --sdk temurin8 --calls
python tools/compat/compare.py /tmp/rivo-calls /tmp/calls-a --calls --port "$PORT"
python tools/compat/compare.py /tmp/rivo-calls /tmp/calls-b --call-paths --port "$PORT"
python tools/compat/sample.py /tmp/rivo-ctor --sdk temurin8 --call-constructors
python tools/compat/compare.py /tmp/rivo-ctor /tmp/calls-c --call-constructors --port "$PORT"
python tools/compat/compare.py /tmp/rivo-ctor /tmp/calls-d --call-resolution --port "$PORT"
```

在 IDEA 2026.3.1 和 Temurin 8u514 实机上采集 205 次请求。以 `8cedcdd` 比较，完整响应相同的为 34 次。加入构造与接收者解析后有 181 次相同，其中成功 132 次，错误 49 次。各组分别是 50/64、45/49、59/65 和 27/27。4 次参考调用达到默认时间限制，另用 60 秒限额重新请求并作为第二组的前 4 项保留。其他差异包括 SDK 内部的实现和调用者、检索外部符号时的模糊匹配和歧义列表。保留失败响应以便核对。

增加 [SDK 调用索引](ARCHITECTURE.md#sdk-调用索引)后重放同一批请求，185/205 的完整响应相同，含 136 次成功和 49 次错误，四组分别为 54/64、45/49、59/65 和 27/27。Collection.stream 和 Optional.orElse 的调用方、Stream.map 的实现以及 Function.apply 的泛型特化可直接核对。一个包含 284 个子节点的调用树仍有 3 处匿名类的代表文件不同。其余差异涉及大范围 SDK 调用方的集合、计数与位置、反射调用、外部名称歧义以及前述 4 次参考超时。字节码无法覆盖只存在于其他平台源码中的调用。没有将这些未匹配结果计为通过。

### 符号文档

严格模式 get_symbol_info 在 Java 声明处返回 documentation，在引用处同时附上 symbolInfo 和声明片段。增强模式两处都保留声明。包声明可以列出索引中的顶层类型。Java 文档显示类型链接、修饰符、参数、初始化表达式和覆盖关系。接口文档按参数位置继承，保留实现中改过的参数名。没有 SDK 配置的普通源码目录不会自动给平台类增加链接。

文档来自工程与只读依赖索引。声明片段、文档和继承内容展开分别限制在 1 MiB。私有方法的非空推断只覆盖直接返回已知 String 操作链的情形。复杂的 Javadoc HTML、插件生成信息、全量数据流注解和 Kotlin 快速文档仍有差异。调用方应将注释与初始化表达式视为工程中的不可信文本。

### 检查和提示

错误默认通过 get_file_problems 报告。传入 errorsOnly=false 可查看未使用声明等警告和适用的日志断点建议。lint_files 的 warning、strong_warning、error 依次过滤低级别提示。JavaPrintToLogpoint 只检查独占执行行的标准输出 println 调用，遵守检查配置和行前抑制。

未使用成员检查使用工程内调用、类型、同名重载和覆盖关系。每个名称最多检查 512 个引用，过于常见的名称、有歧义的绑定及注解入口会跳过部分检查。没有导入的模块、反射、SPI、生成器和工程外调用会使判断不完整。此类提示不能单独用于删除公共 API。

### 文本序列化

参考工具的结构化返回还带有 JSON 文本。采集脚本会保留 outputSchema 中 properties 的声明顺序，严格模式据此渲染嵌套对象和数组。execute_tool 使用真实目标的布局，只返回文本。增强模式继续公开其结构化值。JSON 对象的解析不依赖字段顺序。搜索条目的先后顺序、工作副本 ID 和结果集 ID 仍可能与其他服务进程不同。

## 增强重构

[提取局部变量](guides/refactoring.md#提取局部变量)使用 preview_extract_variable 和 extract_variable，[提取方法](guides/refactoring.md#提取方法)使用 preview_extract_method 和 extract_method，[调整参数](guides/refactoring.md#调整方法参数)使用 preview_change_signature 和 change_signature。三组工具仅在增强模式提供。预览返回差异和计划标识，应用需要写权限和相同计划。严格模式保留基线的 rename_refactoring 及其原始协议。

## Gradle 导入

[sync_gradle_project](guides/gradle.md) 仅在增强模式下注册，遵守项目执行权限。analyze_dependencies 可显示编译、运行和测试源集的外部模块坐标。严格模式沿用现有工具和参数。导入后，构建部分文件、Java 目标级别检查、库导航、应用启动和调试可以使用 Gradle 选择的源集或依赖。离线标志传给 Gradle 的依赖解析器，不能限制构建脚本自行访问网络。

## JVM 性能分析

[analyze_flight_recording 和 profile_run_configuration](guides/profiling.md) 仅在增强模式提供。读取既有文件可用只读模式。新建一次录制需要开发或自主权限，复用 JVM 应用配置。

## 数据库导入

[import_data](guides/database.md#导入数据) 保持 IDEA 的 options 输入约定。省略 options 时不开启任何选项。提供 options 时须同时指定 insertInconvertibleAsNull 和 disableConstraintsAndLockTable。后者的实际范围是 PostgreSQL 普通表与 MySQL InnoDB 表的独占导入，临时暂停外键检查。其他约束和业务触发器仍然运行，响应的 warnings 提醒检查引用完整性。Oracle 在该选项开启时拒绝写入。PostgreSQL 和 MySQL 已验证独占锁。Oracle 已验证普通导入、主键冲突与事务回滚。尚未与 IDEA 实机逐行比对导入和驱动错误。

## Java 空值检查

在[行为对照](#java-8-行为对照)中，分别使用 --nulls、--guards、--contracts 建立三个独立的 Java 8 工程。每个文件单独请求一次 get_file_problems，errorsOnly 设为 false。每批至多 10 个文件，再用三个不同的 min_severity 调用 lint_files。例如在为新工程启动参考服务器并等待索引完成后，可以运行后两条命令。

```sh
python tools/compat/sample.py /tmp/java8-contracts --contracts --sdk temurin8
python tools/compat/compare.py /tmp/java8-contracts /tmp/contract-diff --contracts --port "$PORT"
python tools/compat/check_inspections.py /tmp/contract-diff --details
```

DataFlowIssue 在有明确空值和可能为空时区分 will 和 may。ConstantValue 中的恒定条件默认为 WARNING，已知为空的值默认为 WEAK WARNING。strong_warning 排除后者。支持方法、类等声明上的字面量 @SuppressWarnings、行前 //noinspection 和 ConstantConditions 别名。检查配置仍可覆盖等级。

仅在可解析的源码声明上读取 JetBrains、Spring 的 @Contract 子集和常见可空性注解。检查器处理 null、!null、true、false、通配符和 fail 等结果，保留单向条件的方向。只读检查不执行注解代码。动态代理、未载入的二进制注解、集合元素间关系、复杂的异常路径和多个相关条件仍可能产生误报或漏报。

在 Temurin 8u514 下重放 IDEA 2026.3.1 采集的 220 次调用。表中“同条目”只统计顺序有差异的响应。最后三列只比较 min_severity 为 warning 的批次，每条要求文件路径、位置、等级、描述、检查编号和其余返回字段都一致，保留重复次数。

| 输入 | 完全一致 / 调用 | 同条目 | 其他差异 | 参考提示 | Rivo 提示 | 相同提示 |
|---|---:|---:|---:|---:|---:|---:|
| [空值和拆箱](../tools/compat/inspections/null_cases.py) | 52 / 87 | 12 | 23 | 108 | 92 | 91 |
| [路径和别名](../tools/compat/inspections/guard_cases.py) | 38 / 84 | 7 | 39 | 99 | 69 | 67 |
| [源码契约](../tools/compat/inspections/contract_cases.py) | 42 / 49 | 7 | 0 | 29 | 29 | 29 |

参考端在这三组发出的 74 条 DataFlowIssue 和 52 条 ConstantValue 都有相同记录。Rivo 还发出三条 DataFlowIssue。用同一套 JDK 8 编译并执行这些样例，MaybeCopy 传入 x 和 y 后在第 11 行抛出 NullPointerException，AliasUnknown 和 CatchNull 无参数启动后都在第 9 行抛出同一异常。改成单个参数 ok 后三个程序都正常返回 2。三条提示予以保留，仍算兼容性差异。其余缺项主要是局部变量冗余、写入后未读和代码风格检查。

加上前十九组，1,848 次调用里有 1,438 次成功响应和 176 次错误响应完全一致。其余 234 次包含 81 次生成值差异、68 次顺序差异、7 次参考超时及 78 次其他差异。不同版本的样例数和请求分布不同，请用相同的请求集对比改动。

### Java 8 类型注解和参数

沿用前述检查的调用方式，生成[类型注解](../tools/compat/inspections/type_use_cases.py)和[参数与断言](../tools/compat/inspections/parameter_cases.py)两个独立工程，sample.py 和 compare.py 分别使用 --type-use 或 --parameters。JDK 8 实机捕获来自 IDEA 2026.3.1。所有比较均使用严格模式，计数方式与上表一致。

| 输入 | 完全一致 / 调用 | 同条目 | 其他差异 | 参考提示 | Rivo 提示 | 相同提示 |
|---|---:|---:|---:|---:|---:|---:|
| 类型注解 | 39 / 47 | 4 | 4 | 48 | 45 | 45 |
| 参数和断言 | 42 / 65 | 0 | 23 | 41 | 26 | 26 |

在这两组中，方法参数上的数组元素注解与方法返回的数组元素注解触发不同的提示。严格模式保留这一差别。增强模式从方法返回值继续跟踪数组元素，并检查方法名和参数名后面的数组维度。参数工程使用[最小声明](../tests/fixtures/inspections/parameters)，用于隔离重载、导入和控制流。它与完整框架依赖上的推断可能不同。增强模式识别 AssertJ 的非空断言，保留链中的 as 和 describedAs，遇到可能修改实参的赋值时放弃推断。

五组检查的 332 次请求中，213 次响应完全相同，30 次只有顺序差异，89 次仍有其他差异。325 条参考提示中有 258 条完全相同，含 106 条 DataFlowIssue 和 57 条 ConstantValue。新组剩余缺项主要是未使用的返回值、冗余赋值和测试断言简化。上述统计不涵盖整个 IntelliJ 检查集。

### Java 8 局部变量和赋值

[第六组](../tools/compat/inspections/assignment_cases.py)使用 `--assignments`，覆盖直接返回、别名、异常出口、复合赋值、自增和作用域。以相同的 102 次请求对照，`11f4cf6` 完全匹配 31 次，`d578b6e` 完全匹配 80 次。回放前五组请求时保留原始参考结果。下表沿用前述批次和逐条比较规则。

| 输入 | 完全一致 / 调用 | 同条目 | 其他差异 | 参考提示 | Rivo 提示 | 相同提示 |
|---|---:|---:|---:|---:|---:|---:|
| 空值和拆箱 | 54 / 87 | 19 | 14 | 108 | 103 | 102 |
| 路径和别名 | 49 / 84 | 11 | 24 | 99 | 91 | 89 |
| 源码契约 | 42 / 49 | 7 | 0 | 29 | 29 | 29 |
| 类型注解 | 40 / 47 | 7 | 0 | 48 | 48 | 48 |
| 参数和断言 | 46 / 65 | 2 | 17 | 41 | 30 | 30 |
| 局部变量和赋值 | 80 / 102 | 6 | 16 | 86 | 79 | 79 |
| 合计 | 311 / 434 | 52 | 71 | 411 | 380 | 377 |

同一批次中，57 条 UnnecessaryLocalVariable、38 条 UnusedAssignment、3 条 ParameterCanBeLocal 和 1 条 SillyAssignment 提示均与参考一致。赋值组中还缺少现有方法复用、手动最小值计算、非 ASCII 标识符及包装类型提示。上述数字只适用于列出的样例。未使用变量及重构建议需结合方法副作用、反射和动态调用人工核实。

### Java 8 调用结果和断言库

[返回值样例](../tools/compat/inspections/result_cases.py)采用 `--results`。在 88 个可编译 Java 8 文件中，`8618881` 与参考端的 61 条 `IgnoreResultOfCall` 逐字段一致。整体 115 次响应有 79 次完全相同，原有版本为 26 次。参考端还有 23 条其他检查提示，包括冗余操作、方法引用转换和方法本身的未使用返回值。检查配置的键为 `IgnoreResultOfCall`，源码抑制名称为 `ResultOfMethodCallIgnored`。

同次回放的七组检查共 549 次请求，390 次响应完全一致，54 次只有顺序差异，105 次仍有内容差异。495 条参考提示中 440 条一致，Rivo 另有 3 条已复现的空指针提示。包含前十九组时，共 2,177 次请求，1,696 次成功响应、176 次错误响应完全一致。另有 96 次顺序差异、81 次生成值差异、7 次参考端超时和 121 次其他差异。

参考端在只含最小源码声明的参数样例上，对 AssertJ 风格的调用发出 7 条 `IgnoreResultOfCall` 提示。将声明替换为真实的 Java 8 依赖后，参考端不再发出这 7 条提示，并能沿断言链传播空值信息。为避免把两组行为混用，[二进制断言库样例](../tools/compat/inspections/library_assertions.py)单独比较。

用 `190863f` 和固定的 `--assertion-libraries` 工程重放，99 次响应有 85 次完全相同，2 次只有顺序差异，12 次内容不同。38 条参考提示有 34 条逐字段相等，含全部 20 条 DataFlowIssue。在同一工程上，添加二进制断言规则前 `8618881` 完全匹配 64 次。缺少的 4 条分别涉及废弃的重载、C 风格数组声明、装箱前的空值检查和已知空串的长度。

八组检查共有 648 次请求，477 次完整响应相同，56 次仅提示顺序不同，115 次其他差异。逐条计数，参考端 533 条、Rivo 479 条、其中 476 条相同。加上其他十九组，合计 2,276 次请求，1,783 次成功响应和 176 次错误响应完全相同。98 次顺序差异、81 次生成值差异、7 次参考端超时和 131 次其他差异另计。

### Java 8 二进制注解

使用 [`--binary-annotations`](TEST_STRATEGY.md#java-8-编译依赖的注解) 对比 IDEA 2026.3.1。46 个文件、61 次调用中，`59f7a94` 完全相同的响应有 22 次。读取类文件契约和弃用信息后，44 次完整响应相同，17 次仅提示顺序不同。54 条提示的检查项、级别、描述、位置及行文本全部相同。同一个文件在参考端的单文件与批量检查中，未使用参数提示相对于调用诊断的顺序有时不同，Rivo 使用稳定排序。旧的真实依赖样例里也已正确识别 `Assert.notNull(Object)` 的弃用提示。

同次回放包括前八组，共 709 次调用。524 次完整响应相同，73 次仅顺序不同，112 次有内容差异。587 条参考提示有 531 条匹配，Rivo 额外报告 3 个实际可复现的空指针风险。这里的逐条统计使用批量接口，避免把同一处提示重复计数。

### 调用目标与短名称冲突

在 IDEA 2026.3.1（263.8311.190）和 Temurin 8u514 上重新采集下列 8 组。每次比较用相同的请求、工程和 SDK。下表对照 `82930ad` 和 `fc11be6`，按成功值或错误文本完整相等计数。表中前四组覆盖上文的 205 次调用，不能重复计入总数。

| [样例选项](../tools/compat/calls) | 请求数 | 原基线相同 | 修复后相同 |
| --- | ---: | ---: | ---: |
| --calls | 64 | 54 | 55 |
| --call-paths | 49 | 45 | 46 |
| --call-constructors | 65 | 59 | 62 |
| --call-resolution | 27 | 27 | 27 |
| --call-candidates | 80 | 45 | 72 |
| --call-qualifiers | 72 | 23 | 62 |
| --call-targets | 61 | 28 | 54 |
| --call-collisions | 76 | 27 | 76 |
| 合计 | 494 | 308 | 454 |

`--call-candidates` 和 `--call-qualifiers` 共用前者生成的工程。`--call-targets` 和 `--call-collisions` 分别创建新工程。短名称测试包含不同包、同名方法和继承关系。保留全部错误文字及候选顺序，避免用相同的错误状态掩盖不同的重载建议。剩余差异包括 SDK 调用树、候选数量和并列项的排列顺序。候选匹配仅用于严格模式的只读调用层次查询，不参与源码绑定与重构。

### Java 8 字段读取的判空

[重复读取样本](../tools/compat/inspections/getter_cases.py)针对同一个接收者、局部别名、其他接收者和中途修改分别调用 `get_file_problems` 和不同严重度的 `lint_files`。47 次调用有 31 次完全相同、1 次仅排列顺序不同、15 次内容不同。按单条问题比较，参考端 18 条警告的规则、位置、消息和内容全部一致，包含 12 条空值问题和两条重复条件提示。Rivo 另有 7 条空值告警。

* `Cleared`、`ClearedAlias`、`Argument` 和 `LoopClear` 能用 JDK 8 在报告的行号上复现空指针异常。兼容模式也保留这四条诊断。
* `Volatile`、`Lazy` 和 `Unrelated` 涉及 volatile 字段、延迟执行和未知调用。分析器会放弃先前的非空结论。这三条额外告警没有证明会在样本里实际抛出异常。

回放命令中的 `--getters` 需要用于独立的新工程。用 `python3 tools/compat/check_nullability.py --java-home "$JAVA_HOME"` 可单独验证编译和故障输入，无需启动 IDEA。

### Java 8 转换和调用结果

[类型转换](../tools/compat/inspections/cast_cases.py)和[转换上下文](../tools/compat/inspections/cast_contexts.py)覆盖数值提升、移位、装箱、数组、条件表达式、Lambda、静态访问和重载。明确类型的赋值与作为接收者或实参时采用不同的判定。移除强制转换可能改变方法选择、可变参数的打包方式、空值拆箱时机或泛型可赋值性。

[跨文件方法](../tools/compat/inspections/return_cases.py)、[断言声明](../tools/compat/inspections/assertion_results.py)、[连续调用](../tools/compat/inspections/discarded_chains.py)和[写入效果](../tools/compat/inspections/write_only.py)分别检查调用结果和被丢弃的对象。严格模式对源码中 `org.assertj.core.api` 和子包的非 void 方法应用默认返回值检查，`assertThat` 入口除外。已编译的断言库单独解析。增强模式保留显式检查注解和可验证的实现，不通过包名推断返回值契约。

在本次全工具回放中，统计 `lint_files` 的 `warning` 请求。下表以文件、检查名、消息、行列和严重性逐条比较，并保留重复次数。

| 检查名 | IDEA | Rivo | 完全匹配 |
|---|---:|---:|---:|
| `RedundantCast` | 68 | 68 | 68 |
| `AccessStaticViaInstance` | 9 | 9 | 9 |
| `WriteOnlyObject` | 41 | 41 | 41 |
| `IgnoreResultOfCall` | 176 | 174 | 174 |

两条缺少的提示分别来自同步方法和 volatile 字段读取。两者都可能提供线程可见性保证，Rivo 保留调用。调用代理、拦截器和测试中的验证行为也可能有外部效果。上述规则只提供提示，不会自动删除代码。

## 第十轮 Java 三项工具

表中短版本号对应原 Linux 环境的测量点，恢复分支的复测状态见[说明](research/round10.md#如何读本轮数据)。

使用 Linux 版 IU-263.8311.190 和独立的 IDEA 用户目录。Jackson Databind 和 Guava 的 420 个请求先按固定种子从源码中抽取，全部录制完成后才进行开发和复测。项目布局、SDK、依赖、输入哈希和实现证据见[第十轮记录](research/round10.md)。这里的完整一致指解码后的返回内容相同，包含诊断顺序、文档格式、调用树文本以及分页信息。

| 工程与版本 | 文件完全一致 /120 | 仅忽略顺序后一致 /120 | 命中 | 多报 | 漏报 | 符号一致 /60 | 调用一致 /30 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Jackson · cdd23a2 | 42 | 45 | 372 | 92 | 363 | 39 | 26 |
| Jackson · 91bd1a8 | 51 | 59 | 521 | 31 | 214 | 60 | 30 |
| Guava · cdd23a2 | 42 | 42 | 135 | 17 | 467 | 13 | 26 |
| Guava · 91bd1a8 | 58 | 62 | 357 | 10 | 245 | 39 | 28 |

基线的 Jackson 第 208 个请求有一次工具错误，修复依赖归档的父类候选查找后两组都不再出现工具错误。Guava 的第 136 项由一致变为相差两格缩进。IDEA 首轮使用 4 格，随后两轮都使用 2 格。Rivo 对未显式指定缩进的文件采用检测完成后的值，按首次录制计分。完整分页另行复核，Guava 一组 SDK 入向调用仍有 5 个多项和 2 个缺项，另一组的 371 个调用方均相同。

另取 Commons Lang 的主源码、测试源码和测试依赖重建工程。该样本的历史工程状态无法完全还原，独立于旧表计分。在最初 210 个请求中，91bd1a8 文件完全一致 85/120，命中 318 条、多报 8 条、漏报 145 条。符号 52/60，调用 28/30，其中 4 个为双方相同的歧义响应。另加 29 个定位请求，单独用于复现和回归。

## Java 8 全工具回放

### 2026-12-17 导航重构后的 106 组请求

固定 IDEA Ultimate `IU-263.8311.190` 与 Temurin 8u514，重放 89 个非界面工具的 6,805 次请求。每次只计入一类。增加了 7 组样本，不能用这次通过数减去上次 99 组的通过数衡量改善。

| 逐请求对照 | 次数 |
|---|---:|
| 成功值完全相同 | 4,460 |
| 错误完全相同 | 1,254 |
| 仅动态编号或临时日志路径不同 | 320 |
| 仅结果项顺序不同 | 337 |
| 成功值内容不同 | 351 |
| 错误信息不同 | 74 |
| 成功和错误状态不同 | 3 |
| 客户端失败 | 6 |
| 合计 | 6,805 |

同一批请求上，重构前有 5,278 次成功值或错误完全相同，本次有 5,714 次（84.0%）。原先完全相同的结果全部保留。新增的 436 次全部来自下面两个工具。一次请求和一个工具的权重不同，这个比率不能用于估算整个产品的完成度。

| 工具 | 请求数 | 重构前完全相同 | 本次完全相同 |
|---|---:|---:|---:|
| `search_symbol` | 513 | 387 | 493 |
| `analyze_calls` | 2,238 | 1,809 | 2,139 |

* 符号搜索还有 19 次仅顺序不同。另 1 次是限定 `src/lookup/` 的 `N*`。IDEA 原记录在 10 秒后超时，返回 11 个结果并标注 `partialResultReason`。Rivo 返回 12 个。复制同一个工程、使用独立索引复测，原来的 83 个请求和额外重复的 4 次 `N*` 均完全相同。上表保留原始超时差异。
* [调用结果分类](../tools/compat/check_calls.py)显示 66 次候选顺序不同、1 次候选集合不同、32 次树内容不同。候选通过错误文本返回，前两类计入错误信息差异。树差异涉及同名匿名方法的正文、SDK 引用位置、数量和分页。
* [四种布局的独立对照](research/navigation/verification.md)另有 564 次请求，453 次完全相同。220 次搜索中有 32 次仅顺序不同。344 次调用中有 79 次不同。这个对照及另外 214 次跨 JDK 的语言级别、导入和分页复测均单独计数。后者 214 次完全相同。

### 2026-12-16 的 99 组请求

2026-12-16 在隔离的 IDEA 2026.3.1（263.8311.190）和 Rivo 上比较 99 组共 6,208 次请求。89 个非界面工具均有样本。工具的采样次数不同，以下每个请求只计入一类。使用 `tools/compat/sample.py` 生成独立工程，在 IDEA 运行时用 `tools/compat/compare.py --port` 采集，再用相同参数去掉端口回放。原始响应、日志和数据库配置留在本机。

| 逐请求对照 | 次数 |
|---|---:|
| 成功值完全相同 | 4,082 |
| 错误完全相同 | 845 |
| 仅动态编号或临时日志路径不同 | 320 |
| 仅结果项顺序不同 | 355 |
| 成功值内容不同 | 350 |
| 错误信息不同 | 247 |
| 成功和错误状态不同 | 3 |
| 客户端失败 | 6 |
| 合计 | 6,208 |

4,927 次成功值或错误完全一致，约占 79.4%。另外 320 次仅动态字段不同。调用树歧义提示以文本返回，候选顺序差异计入错误信息差异。

在同一批请求上，`db137d1` 有 4,874 次完全一致。此次增加的 53 次均为 `analyze_calls`，原先完全一致的结果全部保留。其中 1 次来自已有 SDK 反射样本。另 52 次来自 4 组新请求，包括 [SDK 初始化器](../tools/compat/calls/sdk_initializers.py)、[字段路径](../tools/compat/calls/field_readers.py)、[同级子类](../tools/compat/calls/siblings.py)和[泛型原始类型](../tools/compat/calls/raw_types.py)。新组共 93 次，从 40 次增加到 92 次完全一致。余下 1 次是 `Integer.getInteger` 的重载候选顺序差异。

加入[迁移组](../tools/compat/workflows/migration.py)后的 6,115 次请求，在 `148abe9`、`db137d1` 上各有 4,796、4,834 次完全一致。改进来自一次 `convert_java_to_kotlin` 和 37 次 `read_file`。

* 两组 [Java 转 Kotlin](guides/conversion.md)对照共 59 次调用，其中 53 次成功值和 3 次错误完全一致。剩余 3 次差异均来自生成文件的内容。两端都使用 `fix_external_usages=false`。
* 用 Kotlin 2.5.0 和 JDK 8 分别验证两端生成的 35 份 Kotlin 文件。将原工程中未转换的 `Observer.java` 与生成类一起编译，IDEA 输出中的 `Constructed` 构造器为私有，`JavaCalled.inc` 无法静态调用。原程序的 `SafeBranch.length(false, null)` 返回 0，IDEA 输出在入口抛出空指针异常。Rivo 保留两个 Java 调用入口和可空参数，调用方能编译并保持原运行结果。这三处内容差异按原口径计入上表。

此前新增的 [8 组 Java 8 检查](TEST_STRATEGY.md#java-8-声明控制流与字符串)，共 671 次请求。在相同的 6,075 次回放中，基线 `adbe83a` 有 4,467 次完全一致。新版有 288 次 `get_file_problems` 和 36 次 `lint_files` 新达到完全一致，原先完全一致的结果全部保留。旧样本的 5,404 次请求从 4,275 次增至 4,291 次，新样本从 192 次增至 500 次。每个工具的采样权重会随样例增加而改变。

相同的 IDEA 构建、工程和请求也可能产生不同排序。对 `container-flow` 的 97 次请求独立采集三轮，按轮次两两比较，有 20、19、26 次仅顺序不同。两轮 `empty-containers` 的 114 次请求中有 24 次仅顺序不同。两组均未发现内容变化。另在 6 个工程中重启 IDEA，复测 `acronyms`、`pairs`、`suffix`、`fragments`、`candidates`、`qualifiers` 和 `unqualified` 共 540 次调用。516 次一致，24 次仅同一方法的重载候选顺序不同。重复采集不计入上表。

对上述 8 组加上 `write-only`、`results` 和 `discarded-chains` 的 919 次请求，单独按文件、规则、位置、严重级别、消息与重复次数核对 `warning` 级别返回的诊断。IDEA 的 908 条中有 846 条与 Rivo 相同，Rivo 没有额外诊断。包含 233 条 `unused`、101 条 `MismatchedCollectionQueryUpdate` 和 77 条 `JavaPrintToLogpoint`。104 条空容器操作中有 102 条相同。容器传给未知方法后再清空时，Rivo 考虑了外部持有的引用。处理 `a.remove(a.add("x"))` 时，Rivo 先应用实参的写入效果。这两种情况都没有给出空容器提示。还缺少部分方法引用、构造器简写和重复分支建议。

* 35 组调用树专项中有 1,834 次 `analyze_calls`，其中 1,563 次完全相同。另有 2 组综合样本中的 30 次也完全相同。合计 1,864 次中，1,593 次完全相同，239 次仅候选顺序不同，1 次候选集合不同，31 次树内容不同。`riv` 返回了参考端的全部 146 个候选，另外多出 40 个。SDK 反射的 37 次对照已全部相同。
* 单独看 [SDK 分页](../tools/compat/calls/sdk_pages.py)，7 个方法的 17 页均有差异。以每个方法内的调用方签名为键，IDEA 返回 6,855 个，Rivo 返回 6,952 个，交集 6,855 个。共同项有 37 个次数不同、13 个文件路径不同。17 页均通过偏移、总数和重复检查。与 `db137d1` 相比，补齐了样本中遗漏的 9 个签名。多出的签名从 101 个降至 97 个，分别来自 `tools.jar` 的 92 个、`jconsole.jar` 的 4 个和 `rt.jar` 中的一处匿名类初始化。部分额外调用能在字节码中确认，SDK 的可见范围和归属仍需核对。
* 三次状态差异分别涉及参考端下载跨库驱动失败、Rivo 拒绝有损 US-ASCII 预览，以及参考端堆代理不可用。客户端失败单列，不按成功处理。
* 严格模式允许以首条记录的列数筛选 CSV 预览。导入会拒绝存在被筛掉记录的快照，详见[数据交换](guides/database.md)。
* 查看单项检查差异时，用 `tools/compat/check_inspections.py --details` 比较有重复计数的文件、规则、行列和消息。完整响应对照还包含文件顺序、缺省行和问题排列。
