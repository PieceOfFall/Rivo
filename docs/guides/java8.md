# 在 JDK 1.8 项目上运行 Rivo

为项目选择包含 java、javac、jar 与 javap 的完整 JDK 8。普通索引、文本查询和重构使用 Rust。Kotlin 2.5、Vineflower 以及 Gradle 9 需要较新的工具运行时。可单独指定 JDK 17 以上的安装目录。主要验收组合为 Temurin 8u514 和 21。

```sh
export RIVO_JAVA_HOME=/path/to/jdk8
export RIVO_TOOLS_JAVA_HOME=/path/to/jdk21
# Java 和 Kotlin 混编时可直接指定包含 lib/kotlin-compiler.jar 的发行目录
export RIVO_KOTLIN_HOME=/path/to/kotlinc
rivo --root /path/to/app doctor
rivo --root /path/to/app --profile development call build_project '{}'
rivo --root /path/to/app --profile development mcp
```

可先运行 doctor 或在增强模式调用 inspect_toolchains。检查 projectJdk.major 和 build.javaTargets 是否与工程一致，辅助程序需要较新版本时核对 toolsJdk.major 及 build.hostJdk。located 表示本机元数据和预期文件存在，命令不运行 JVM、Wrapper 或工程代码。是否能完成构建仍需编译验证。无可用 JDK 时，普通源码查询仍可使用。

| 入口 | 使用的 JDK |
|---|---|
| 项目 SDK | 优先 RIVO_JAVA_HOME，其次 JAVA_HOME，再查 PATH 中的 javac。变量使用绝对路径。当前同一服务进程使用一个项目 SDK |
| 库搜索和源码 | JDK 8 的 src.zip 和 jre/lib/rt.jar。新版 JDK 使用 lib/src.zip 和 jmods |
| 应用启动、调试、覆盖率 | 使用项目 java。直接编译用项目 javac，显式目标 1.8 在 Java 8 传 -source 和 -target，在较新 javac 传 --release 8 |
| Java 与 Kotlin 混编 | 独立 Kotlin 编译器在工具 JVM 上执行，读取项目 JDK 并控制 JVM 目标。较新 SDK 面向旧目标时用 -Xjdk-release 限制 API |
| Maven | 使用项目 JDK，优先工程 Wrapper。Java 8 可使用 Maven 3.x。构建插件及依赖也需支持 8 |
| Gradle | 优先工程 Wrapper。Gradle 9 的宿主 JVM 与项目 JDK 分开。通过临时初始化配置提供项目工具链默认值，工程显式指定的版本优先 |
| 脚本和反编译 | 工具 JVM 运行可选组件。未提供现代 JDK 时，读取字节码可使用项目 javap 的指令清单 |

Kotlin 发行目录按 RIVO_KOTLIN_HOME、KOTLIN_HOME、PATH 中的 kotlinc 依次查找。可直接用独立发行包，无需将脚本添加到项目 PATH。直接调用编译器时工具进程设定最大堆为 384 MiB。大型工程应使用项目的 Maven 或 Gradle 构建。

Java 8 的启动位置和构建失败详情可通过[执行对照](../MCP_COMPATIBILITY.md#构建启动和终端)检查。样例由 JDK 8 直接编译，运行时输出 java.specification.version，并检查 .iml 声明的资源、程序参数和环境覆盖。

普通目录只有 `.idea/misc.xml` 或部分模块文件未提交时，仍读取工程的 `ProjectRootManager.languageLevel`。模块 `LANGUAGE_LEVEL` 优先。两者未设置时，可从 `.idea/compiler.xml` 的 `bytecodeTargetLevel` 推断相同的源码级别和目标，模块设置先于工程设置。SDK 名称属于用户自定义标签，不用于推断。Maven、Gradle 工程按各自构建模型选择级别。当源码与字节码版本有意分开时，应使用工程构建工具确认结果。

切换项目 SDK 后重启服务。IDEA 的 languageLevel 和模块 LANGUAGE_LEVEL、POM 和 Gradle 的兼容级别在工程模型内解析。直接编译控制目标字节码。多种目标级别混在同一批次时，请使用工程自己的分模块构建。项目文件中的 SDK 显示名称不授予执行任意本机程序的权限。

## 只读检查

get_file_problems 和 lint_files 读取项目语言级别。Java 的模块声明、局部变量类型推断、文本块、record、模式匹配等特性会与该级别比较。Rivo 按需读取[内置 Java SE 版本索引](../../crates/java-se/data/README.md)，核对部分高版本类型和方法，包括显式导入、静态导入、可确定的通配符导入和完整包名。即使机器上只有 JDK 8 或没有 JDK，只要能从工程文件确定目标版本，就能做这项静态检查。

签名检查按可确定的类名、成员名、参数个数和可变参数判断。连续调用只在可用候选的 JVM 返回类型一致时继续推导。Kotlin 对 Java 类型的显式导入与类限定调用执行检查，避免将标准库扩展误判为新版 Java API。版本索引根据 OpenJDK 25 的历史签名构建，覆盖 8 到 25，按稳定 API 的可用时间和相应版本的继承关系判断。预览模式、第三方回移植和 API 移除暂不纳入判断。重载签名差异、动态调用、跨库复杂继承和无法确定接收方的调用仍需要实际编译确认。此项不会运行构建脚本。

### 类型与重载

Java 8 的诊断会在变量声明、普通赋值、条件与返回语句中核对已知类型。类型擦除保留数组维度和可变参数，多重上界取最左侧。数组的引用协变和基础类型数组分别处理。整型常量可以在表示范围内缩小或装箱。字面量、字符转义、有限深度的整数运算和部分 final 引用可提供常量值。

重命名和修改方法签名也会检查擦除冲突。依赖不完整、多层泛型约束、编译期生成类型、复杂常量表达式可能影响判断。实际变更仍建议执行构建和测试，参考[编译器对照](../TEST_STRATEGY.md#java-诊断与编译器对照)。

## 查看依赖 JAR 声明

工程只有编译依赖时，`get_symbol_info` 仍可以返回声明摘录、契约注解和编译期常量。以 `String @Nullable []` 为例，注解在数组维度前，作用于整个数组。把注解写在字符串类型上的声明具有不同含义。弃用说明和标记为 `@Documented` 的声明注解会进入快速文档，其他注解可在 `declarationText` 中查看。

没有源码附件时，`declarationLine` 是生成的声明视图中名称所在行，摘录会向前包含相应注解。此行号可能与完整反编译结果不同。静态初始化块里的计算不会执行，例如 `Integer.parseInt("4")` 初始化的字段仅显示声明。

## 查看标准库声明

get_symbol_info 可直接查询 Java 8 的 `String.substring`、`List.get`、`Map.Entry` 等声明。为了让返回的位置可以再次读取，请为服务配置含源码的完整项目 JDK。若 `declarationFile` 包含 `src.zip!/`，把整个字符串传给 read_file 的 `file_path`，并将 `declarationLine` 用作 `offset`。它相对当前项目计算，不能当作任意磁盘路径访问。SDK 文件只读。构造器的行号指向类声明，请查看 documentation 确认所选重载。

当环境中只安装了新版 JDK 时，Java 8 项目仍按自己的 API 级别解析。源文件和其中的注释来自本机 JDK。要核对生产版本的确切实现和行号，需让 RIVO_JAVA_HOME 指向对应的 JDK 8 安装。可参见[标准库实机对照](../MCP_COMPATIBILITY.md#java-8-标准库文档)。

## 复现

准备好 Maven 3、Gradle 9、Kotlin CLI 和可选的 [覆盖率代理](coverage.md)。将 [测试策略](../TEST_STRATEGY.md) 中 springboot2 提交检出到 fixtures/RuoYi-Java8。需要在可信的验收环境执行下列命令。

```sh
export JAVA_HOME="$RIVO_JAVA_HOME"
export PATH="$JAVA_HOME/bin:$PATH"
java -version
javac -version
cargo build --locked
cargo test --workspace --locked
python3 -m tests.jvm.jdk8 --binary target/debug/rivo --java8 "$JAVA_HOME" --tools "$RIVO_TOOLS_JAVA_HOME"
python3 -m tests.refactoring.corpus fixtures --binary target/debug/rivo --java8 --format --maven
python3 -m tests.protocol.jvm_client target/debug/rivo
```

JDK 8 验收包含 Java 与 Kotlin 的类文件主版本 52、在真实 1.8 进程中执行、拒绝 Java 9 的 List.of，以及构建失败后保留上一次的正确输出。若项目测试或构建插件自行选择其他 JDK，需另行核查它们的实际运行环境。

Java 源码的重载调用按调用方文件所在模块的目标版本分析。主源码和测试源码可使用不同级别。以 StringBuilder 为例，JDK 8 中它不能传给 Comparable 参数，Java 11 起可以。若同一方法还接受 Object，目标版本会影响引用查找和重命名。请在构建文件或 IDEA 配置中明确语言级别。只配置工具 JDK 不能消除此类歧义。

静态检查也会区分部分同参数个数的重载和 Java 构造器。只有实参能精确匹配，且较旧的候选都明显不兼容时才提高所需版本。可单独运行以下对照测试，检查同一段字符集转换代码在 Java 8、9、10 目标下的静态报告和实际编译错误行号。Java 8 使用原生 javac，Java 9 和 10 使用 JDK 21 的 --release。

```sh
python3 -m tests.jvm.jdk8 --binary target/release/rivo --java8 /path/to/jdk8 \
  --tools /path/to/jdk21 --systems overloads
```

Java 8 工程的受检异常检查支持[只有 class 的编译依赖](../MCP_COMPATIBILITY.md#只有字节码的-java-8-依赖)。普通目录可把第三方 JAR 放在 `lib` 或 `libs`。Maven 需要先把所用版本缓存到本地仓库，IDEA 工程使用模块声明的库，Gradle 可在受信环境执行 `sync_gradle_project`。诊断无须在本机安装相同版本的依赖源码。静态解析不能保证所有依赖都能在 Java 8 上加载，发布前应使用 JDK 8 编译并运行测试。

[JFR 性能录制](profiling.md) 需要项目运行时包含 Flight Recorder。已使用 Temurin 8u514 验证录制、分析和跨模块源码定位。没有 JFR 的旧版运行时仍可使用纯 Rust 离线分析已生成的 2.0 或 2.1 文件。
