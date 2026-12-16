# Gradle 工程

Rivo 可直接读取 Groovy 与 Kotlin 构建文件、settings 中的模块目录、共享配置和版本目录。只读分析不会运行 Gradle。变量、插件、平台依赖和版本冲突会改变实际使用的 JAR。需要精确类路径时，请在可信的根工程同步一次。

## 用 JDK 8 开发

```sh
export RIVO_JAVA_HOME=/opt/jdk8
export RIVO_TOOLS_JAVA_HOME=/opt/jdk21
rivo --root /work/service doctor
rivo --root /work/service --profile development --enhanced call sync_gradle_project '{"offline":true,"timeout":180000}'
rivo --root /work/service --enhanced call analyze_dependencies '{"module":"app","classpath":"compile"}'
rivo --root /work/service --enhanced call analyze_dependencies '{"module":"app","classpath":"runtime","library":"org.slf4j:slf4j-api"}'
```

优先使用项目 Wrapper。Gradle 9 需要较新的宿主 JVM，Rivo 将项目 JDK 提供给 Gradle 工具链。项目显式选择优先。检查同步结果中每个模块的 javaVersion 和 testJavaVersion。例如项目目标为 8 时，Java 字节码应为 52。实际编译选项以构建文件为准。更多说明见 [JDK 8 指南](java8.md)。

sync_gradle_project 是增强工具，需要 development 或 autonomous 权限。默认 offline 为 true，传递 Gradle 的 --offline 参数。Wrapper 首次使用可能下载 Gradle 发行版。构建逻辑有当前用户的系统权限，可以访问网络和项目外文件。完全离线的环境需预装发行版、插件和依赖，并在系统层隔离网络。确需联网解析依赖时可显式传入 offline 为 false。

## 读取同步结果

analyze_dependencies 的 classpath 可取以下值。未同步、输入变化或缓存不可用时，resolution 为 gradle-declarative，libraries.incomplete 为 true。成功同步后是 gradle-resolved，可按选定版本筛选外部坐标。嵌套项目用冒号连接，例如 services:billing。

| 名称 | Gradle 提供的类路径 |
|---|---|
| compile | main.compileClasspath，通常含 compileOnly |
| runtime | main.runtimeClasspath，通常含 runtimeOnly |
| testCompile | test.compileClasspath |
| test | test.runtimeClasspath |

同步使用 Gradle 公开 API 查询 JVM main 和 test 源集、编译目标、模块输出、传递依赖和最终文件顺序。它不主动请求 classes 或 test 任务。返回结果以外部模块坐标为单位，文件依赖与项目输出仍用于编译和运行。普通符号查询可通过 include_external 定位 JAR 及已下载的源码。项目目录、Gradle 本地依赖缓存和 Maven 本地仓库以外的文件会被拒绝。更改外部仓库、用户级初始化脚本、依赖锁、环境变量、工具版本或动态依赖后应重新同步。

选取文件的 build_project 按源集拆分，将同批次的上游结果传给下游。没有有效导入时，可在已授权的构建中调用 Gradle 取得当前类路径。直接编译不运行 Java 注解处理器。需要生成代码、定制任务或插件时使用工程完整构建。执行或调试应用会重新请求 Gradle 构建所选 main 的运行时依赖，按原顺序启动 JVM，忽略无关模块。无法确定模块时会加载全部候选，有同名入口时需要明确指定模块。

## 失效与限制

导入前后核对工程内的构建输入。读取时重新计算已登记文件的内容摘要，检查模块和脚本所在目录、gradle、buildSrc、build-logic 中的新增输入，并复核 JAR 时间、长度和可用的文件身份信息。包括 Git 忽略的本地构建约定。缓存保留摘要及类路径，避免保存 Gradle 输出或属性值。普通源码编辑不要求重新同步。

每份模型最多 24 MiB，最多 4,096 个 JVM 模块、131,072 个类路径条目和 16,384 个构建输入，输入总计上限 64 MiB。脚本可以任意读取文件，任意外部输入、未登记目录中新建的脚本、复合构建、Android 变体和自定义源集暂不保证自动识别。测试步骤见[验收说明](../TEST_STRATEGY.md#gradle-jvm-工程)。
