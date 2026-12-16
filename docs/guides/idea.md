# IDEA 模块工程

在不使用 Maven 或 Gradle 的目录中，Rivo 会读取 .idea/modules.xml 和它引用的 .iml。源码根、测试根、资源根、排除目录和模块依赖来自这些文件。支持 $PROJECT_DIR$ 与 $MODULE_DIR$。多个 .iml 放在同一个 .idea/modules 目录时，按声明的内容根和源码根确定归属。多个模块争用同一个源码根时，请先消除冲突。

## 使用

查询模块与依赖只读元数据，不执行工程脚本。

```sh
rivo --root . call get_project_modules '{}'
rivo --root . --enhanced call analyze_dependencies '{"module":"app"}'
rivo --root . doctor
```

确认工程可信后，可在开发模式编译或启动。以下示例假定 app 引用了 api 模块。

```sh
rivo --root . --profile development call build_project '{}'
rivo --root . --profile development call build_project \
  '{"filesToRebuild":["app/src/app/Main.java","api/src/example/Api.java"]}'
rivo --root . --profile development call execute_run_configuration \
  '{"filePath":"app/src/app/Main.java","line":8}'
```

## Java 8 兼容性

每个模块单独选择语言级别。若 api 使用 JDK_1_8，app 使用 JDK_17，选用能编译两个目标的项目 JDK，例如 JDK 21。Rivo 直接调用 javac，分别传递 --release 8 和 --release 17。生成的类文件版本分别为 52 和 61。Java 8 模块误用 List.of 会编译失败。原生 JDK 8 通过 -source 1.8 和 -target 1.8 构建 Java 8 源码。详见 [JDK 配置](java8.md)。

一个进程沿用同一项目 SDK 启动 JVM。若要实际在 Java 8 下运行，使用 RIVO_JAVA_HOME 选择 JDK 8，且应用和它需要的依赖均须兼容 Java 8。辅助工具 JDK 不改变应用运行时。

## 模块隔离与缓存

* 多模块工程分别编译生产和测试源码。主程序看不到未声明的兄弟模块、测试类和测试资源。COMPILE、RUNTIME、PROVIDED、TEST 限定可见范围。编译时，间接依赖还要满足导出条件。运行时沿依赖关系加入所需模块的类和资源。
* 文件入口和指明模块的启动配置只准备所需模块。运行主程序会跳过测试源码。未指明模块的命名配置可能需要先构建整个工程再匹配类文件。类名跨模块重复时应显式声明模块。
* 不传 filesToRebuild 时，按源码集校验源码、编译器、模块描述和上游版本。修改上游会使下游重新编译，避免沿用旧常量。rebuild 为 true 会忽略完整构建缓存。部分文件输出不作为可复用的完整源码集。
* 经所有编译步骤成功后，才把临时输出切换为当前结果。构建失败保留此前成功编译的类。资源直接来自工作区。输出在 Rivo 缓存中，不改写工程的 out 目录。

此路径使用本地编译器，不执行注解处理器、IDE 插件或自定义 JPS 构建任务。循环模块依赖、依赖测试产物的自定义布局、每个模块各自指定的 SDK 安装目录仍有限制。兼容测试见[工程验收](../TEST_STRATEGY.md#idea-模块构建)。

## 本地库

读取模块中的 module-library 声明，以及 .idea/libraries 中按库名匹配的项目库。CLASSES 可指向 JAR、ZIP 或类文件目录。SOURCES 可提供用于搜索和声明文档的源码归档。jarDirectory 支持递归枚举。识别 $PROJECT_DIR$、$MODULE_DIR$ 和 $MAVEN_REPOSITORY$，Maven 仓库可通过 RIVO_MAVEN_REPO 单独配置。缺失、根目录外、远端及未知宏的库不会自动下载或作为本地路径加载。

```sh
rivo --root . --enhanced call analyze_dependencies \
  '{"module":"app","classpath":"compile","resolveLibraries":true}'
rivo --root . --enhanced call analyze_dependencies \
  '{"module":"app","classpath":"testCompile","library":"shared"}'
```

返回 resolution 为 idea-libraries。libraries.items 列出库所属模块、名称、作用域、是否导出、类路径及源码路径。available 表示声明的二进制路径在本地存在且可访问，归档内容仍需在打开时验证。incomplete 为 true 时先检查路径和仓库。输出使用工程相对路径或 Maven 仓库宏。以下为直接依赖的可见范围。

| 作用域 | compile | runtime | testCompile | test |
|---|---|---|---|---|
| COMPILE | 是 | 是 | 是 | 是 |
| PROVIDED | 是 | 否 | 是 | 是 |
| RUNTIME | 否 | 是 | 否 | 是 |
| TEST | 否 | 否 | 是 | 是 |

Unix 下缓存键包含归档文件大小、修改时间、设备号、inode 和纳秒级状态变更时间。类目录按类文件和 Kotlin 模块元数据的内容计算，其他系统缺少可靠时间戳时读取归档内容。应用级全局库、远端仓库同步和外部源码目录的直接导航尚未实现。
