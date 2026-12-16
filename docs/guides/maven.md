# Maven 本地依赖

Rivo 可从工程和本地仓库解释一个类库为何出现，支持 Java 8 工程。模型发现、依赖解析与库导航全在 Rust 进程内完成，不读取 Maven 认证配置，不启动 Wrapper，不联网下载构件。默认查找用户的 .m2/repository，可用 RIVO_MAVEN_REPO 指定已有仓库。

## 查询路径

```sh
export RIVO_MAVEN_REPO="$HOME/.m2/repository"
rivo --root /path/to/project --enhanced call analyze_dependencies \
  '{"module":"ruoyi-admin","library":"org.springframework.boot:spring-boot-autoconfigure"}'
rivo --root /path/to/project --enhanced call analyze_dependencies \
  '{"module":"ruoyi-admin","classpath":"runtime","limit":50}'
```

普通查询列出构建文件中的直接声明和模块关系。传入 resolveLibraries=true、library 或 classpath 任一项即查询 Maven 本地仓库。classpath 支持 compile、runtime 和 test，默认 compile。按 groupId:artifactId 筛选 library。省略 module 时保留各模块的独立路径，同一构件可能在不同模块各出现一次。通过 offset 和 limit 翻页，默认每页 100 项，最多 500 项。

| 字段 | 说明 |
| --- | --- |
| path、depth | 从所选模块到该构件的引入链与边数 |
| scope、classifier | 解析后的作用域和构件分类 |
| managedBy | 指定版本的依赖管理 POM，有显式版本时可能为空 |
| relocatedFrom | Maven 迁移声明中的旧坐标，仅发生迁移时提供 |
| descriptorAvailable、jarAvailable | 本地是否有可解析的描述文件和对应 JAR |
| incomplete、warnings | 所选范围中的缺失构件、无法解析的声明、循环和其他限制 |
| unresolvedManagement | 无法静态解析的依赖管理条目数。管理条目本身不会引入库 |

## 解析范围

识别 reactor 内模块与父工程、仓库父 POM、属性、导入的 BOM、管理版本、常用作用域、普通 JAR、按分支的排除与可选依赖、固定坐标迁移。版本冲突优先最短路径，同一层优先声明较早的依赖。解析有文件大小、节点数和深度限制。未解析的 POM 不会触发远程请求。

通过 `search_symbol` 指定 include_external=true 可以查找这些库中的类。源代码 JAR 存在时优先导航到源码。`trace_spring_autoconfiguration` 可直接读取依赖发布的注册信息，排除只在测试类路径中的 JAR。

这是已缓存依赖的静态分析。Maven profiles、版本区间、动态 SNAPSHOT、用户 settings、构建扩展、系统属性与插件计算的依赖仍可能造成差异。不会把 POM 中指定的任意 systemPath 当作本地库根目录。需要完整构建证据时使用受信任工程的 build_project。

## 编译、运行与调试

在可信工程中使用 development 配置。指定 filesToRebuild 会按模块及源码集拆分批次，按依赖顺序直接运行项目的编译器。每批单独选择 Java 级别、源码路径、外部 JAR、依赖模块输出和生成源码目录。同一请求中，后续批次可读到先前成功批次的临时产物。所有批次编译成功后才更新 Rivo 的类缓存。主源码编译可用 provided，无法引入只作运行或测试的依赖。

```sh
rivo --root /path/to/project --profile development call build_project \
  '{"filesToRebuild":["app/src/main/java/demo/App.java"],"timeout":90000}'
rivo --root /path/to/project --profile development call execute_run_configuration \
  '{"configurationName":"Example","timeout":120000}'
```

单文件模式不执行 Maven Wrapper、构建插件或 Java 注解处理器。缓存未准备好、依赖 Kotlin 产物或需要额外生成代码时，可先用不带 filesToRebuild 的 build_project 运行工程的 test-compile。Java 8 使用项目 JDK 8，也可以在支持 --release 8 的新版 JDK 中针对 Java 8 编译。

应用启动、调试、覆盖率都先运行工程构建，再根据启动点或保存的运行配置选出模块。缺少模块名时，可从唯一的主类输出定位。运行类路径保留所选模块、依赖模块及运行时 JAR，排除仅编译或测试需要的库。静态图不完整时会尝试 Maven 的 dependency:build-classpath。该回退受项目执行权限约束，需要本机可用的依赖插件。自定义输出目录、动态构建逻辑、活动 profile 和系统路径仍可能影响结果。
