# 验收边界

## 类型名和快照

执行 `cargo test --locked -p rivo-java --test qualification`。这些[公开接口测试](../crates/java/tests/qualification.rs)在旧、新两个读者间切换同长度的导入、替换声明，并检查同名继承类型和临时类目录互不影响。并发测试让四个读者查询超过缓存容量的名称。大工程用 `benchmarks/inspections.py --compare-bin` 交替运行，逐项验证所有诊断，详见[性能测量](PERFORMANCE.md#类型名缓存)。

## Java 诊断与编译器对照

在 JDK 8、21、25 下分别设置 JAVA_HOME 和 PATH。下列检查覆盖两个只读接口、行列位置、单项与批量结果一致性及真实编译结果。

```sh
cargo test --locked -p rivo-engine --test analysis -- control_flow::
cargo build --locked
python3 tools/compat/check_diagnostics.py --binary target/debug/rivo
cargo test --locked -p rivo-engine --test analysis -- java_types:: rename::erased_array rename::array_components
python3 tools/compat/check_diagnostics.py --binary target/debug/rivo --types
cargo test --locked -p rivo-engine --test analysis -- exceptions::
python3 tools/compat/check_diagnostics.py --binary target/debug/rivo --exceptions
```

[脚本进程测试](../tests/inspection_kts.rs)通过 `cargo test --locked --test inspection_kts` 运行。配置工具 JDK 和 Kotlin 后验证 Java、Kotlin PSI 的逐字快照、脚本示例隔离、独立结果文件、异常退出和取消。项目 JDK 为 8 时另设 `RIVO_TOOLS_JAVA_HOME`。未配置工具链时跳过依赖编译器的用例。

[诊断对照程序](../tools/compat/check_diagnostics.py)仅供验收，直接调用所选 JDK 的 `javac`，禁用注解处理器，逐文件独立编译，并校验诊断标识与文件位置。JDK 8 直接编译，较新版本指定 --release 8。控制流组有 42 个错误样本、14 个正常样本。类型组有 38 个错误样本、38 个正常样本。受检异常组有 120 个错误样本、52 个正常样本，含字段和初始化块、构造器委托、重写、资源、Lambda、方法引用和泛型供应器。逐文件比较结果集合。诊断文字与列号以 [IDEA 实机对照](MCP_COMPATIBILITY.md#java-控制流诊断) 为准。测试程序不会编译用户工程。

### Java 8 库文档

```sh
cargo test --locked -p rivo-engine --test analysis -- dependency_checks:: libraries:: documentation::sdk::
cargo build --release --locked --bin rivo
python3 -m tests.projects.idea_libraries
python3 benchmarks/quick_documentation.py --rounds 5
python3 benchmarks/quick_documentation.py --rounds 5 --no-sdk
python3 benchmarks/quick_documentation.py --rounds 5 --sdk
```

[接口测试](../crates/engine/tests/analysis/dependency_checks/documentation.rs)检查二进制重载、可变参数、嵌套接口、方法引用和本地 JDK 接口说明。另检查主代码与测试依赖隔离、库顺序更改和自定义名称的源码附件。[基准](../benchmarks/quick_documentation.py)需要 JAVA_HOME 指向 JDK 来生成一次性库。--no-sdk 在启动服务之前再将 RIVO_JAVA_HOME、RIVO_TOOLS_JAVA_HOME 和 RIVO_VINEFLOWER_JAR 指向不存在的路径。此时验证声明文件、部分行号和歧义结果。完整的响应比较使用[实机参考](MCP_COMPATIBILITY.md#java-8-二进制库文档)。

[SDK 文档测试](../crates/engine/tests/analysis/documentation/sdk.rs)在本机安装了源码的前提下，检查跳转位置能否交给 read_file、重载、字段调用、泛型参数继承、方法链接和外部注解。分别用 JDK 8、21、25 运行，工程语言级别仍为 8。用 isEmpty 作正例，检查新版类、字段、无参和多参数重载以及构造器不会通过备用路径返回。--sdk 基准需要带源码的 JDK 8，对声明文件和实际源码行做独立校验。完整 Markdown 和返回值见[标准库对照](MCP_COMPATIBILITY.md#java-8-标准库文档)。

### 符号搜索与调用目标

```sh
cargo test --locked -p rivo-engine --test workspace -- search::
cargo test --locked -p rivo-engine --test analysis -- libraries::navigation:: calls::candidates::
cargo test --locked -p rivo-classpath -- classfile::owner
cargo test --locked -p rivo-syntax --test owner_visits
```

先确认 `JAVA_HOME` 和 `PATH` 中有可执行的 `javac` 和 `jar`。分别用 JDK 8、21、25 跑公开接口测试，尤其要保留 Java 8 依赖配现代工程的组合。附件样例在工作区外临时编译，覆盖带调试信息、仅有参数表、缺少文件名、独立顶级类、成员类、泛型擦除和源码版本不匹配。按完整返回值检查路径、行列、分页、候选顺序与歧义提示。SDK 自带的方法也会命中模糊查询，不能把 JDK 8 的结果条数套用到新发行版。

参考端及重放过程见 [IDEA 导航复核](research/navigation/verification.md)。遇到差异先固定构建、SDK、依赖、工程和索引状态，再追溯首个不同的分支。仅顺序不同也保留原比较结果。只有在独立的 IDEA 对照中观察到顺序变化，才把相应的平局列为不稳定。

### JDK 8 调用层次

```sh
cargo test --locked --test stdio sdk_calls::
cargo test --locked --workspace --test analysis -- calls:: rename::
cargo test --locked -p rivo-engine --test analysis -- exceptions:: dependency_checks:: documentation:: libraries::
python3 benchmarks/call_hierarchy.py --rounds 20
python3 benchmarks/call_hierarchy.py --rounds 20 --enhanced
python3 benchmarks/call_hierarchy.py --rounds 20 --sdk-pages
```

将 JAVA_HOME 与 PATH 指向同一 JDK。前两行是调用和改名回归，在 8、21、25 分别运行。第三行另测异常、依赖及文档。后三行需要带源码的 JDK 8 和预先构建的优化版。基准以空缓存启动服务，检查调用树返回的签名及关键次数，区分首个请求、每种形态的预热和稳定轮换。另见[实机对照](MCP_COMPATIBILITY.md#调用树)。

[临时 SDK 用例](../tests/stdio/sdk_calls/conditional.rs)用当前 JDK 编译包含常量分支、重载和嵌套构造器的样本。通过 MCP 检查源码和字节码的次数合并、路径展开、进程重启、缓存损坏以及替换和移除源码附件。`--sdk-pages` 逐个记录 8 个 SDK 入向查询在空缓存进程和重启进程中的首次耗时，核对每次响应的 SHA-256，并单列源码缓存大小。

[源码用例](../crates/engine/tests/analysis/calls)验证构造器重载、字段初始化、父类显式调用、递归及分页。由 [JAR 用例](../crates/engine/tests/analysis/dependency_checks/hierarchy.rs)在工程外编译 Java 8 类并只放入字节码。检查链式接收者、函数式接口、带异常处理的构造器和参数中的临时对象。[模块用例](../crates/engine/tests/analysis/dependency_checks/idea.rs)在两个模块的四个源码目录中验证测试依赖的可见性，包含正向、反向、翻页和无效路径。

### 实际工程的冷启动和热恢复

[诊断基准](../benchmarks/diagnostics.py) 使用 Linux 上的优化构建和干净的样例检出目录。由 JAVA_HOME 与 PATH 指定项目 JDK。分别用 JDK 8、21、21、25 运行下列命令。

```sh
python3 benchmarks/diagnostics.py fixtures/RuoYi-Java8 --files 266
python3 benchmarks/diagnostics.py fixtures/RuoYi-Vue --files 266
python3 benchmarks/diagnostics.py fixtures/spring-petclinic --files 50
python3 benchmarks/diagnostics.py fixtures/spring-framework --files 9302
```

每个工程使用独立临时缓存，连续启动两个增强模式 MCP 服务以便获取每个文件的检查状态，每次最多 300 个文件。默认要求两轮错误总数均为零。跳过、截断、返回文件不符或诊断列表变化都会失败。可指定 --report 把错误的相对路径、行列和描述保存在本地。此测试用于检查已知有效工程上的误报，无法单独量化漏报率。

## 公众接口

* 文件服务。给出项目根和路径，检查 UTF-16 坐标、读取范围、符号链接、并发写冲突和失败后文件内容。这里不验证外部编译器。
* 语义查询。使用真实 Java 文件验证声明、重载、引用、跨模块和框架映射。独立记录无法静态确定的调用。检验不会修改同名无关符号。
* CLI 与 MCP。启动实际进程发 initialize、tools/list、tools/call 和取消通知，比较输出、错误和文件副作用。以 IDEA 2026.3.1 为对照，文档匹配和实机差异测试单独记录。
* 构建、运行、调试。使用临时工程和真实 JDK，验收退出码、超时、资源回收和调试上下文。所有需要执行用户代码的测试在隔离的测试工程中运行。
* 数据库。分别在五种真实服务上验收连接、读写权限、分页、查询取消及凭据脱敏。跳过项不计入已验证。
* 性能。使用 release 二进制记录机器配置、工程版本、冷暖状态、P95、峰值 RSS 和持久存储量。编译、调试目标等子进程与服务本身分别计量。

## 工程样本

| 仓库 | 固定提交 | 重点 |
|---|---|---|
| spring-projects/spring-petclinic | 3be767b4d6ebde5e331302c546d31a3e6884737c | Owner.getPet 重载 |
| yangzongzhuan/RuoYi-Vue | e7e155063cfd8d6993625835b5bd3910260cc981 | Service → Mapper → MyBatis XML |
| yangzongzhuan/RuoYi-Vue · springboot2 | 5c8810b500b1c236f0e79d298324e268089fa480 | JDK 8 多模块构建、Mapper 重构和字节码 |
| spring-projects/spring-framework | 0f5917c1f22796e71dfaba6b81f2afd563e2c64c | 大型 Gradle 多模块、索引 |
| FasterXML/jackson-databind | b9f9caa8a70a604667a27472725bf513471400f6 | Java 17 模块、泛型继承、依赖源码和成员检查 |
| google/guava | 8868c096cfdabbe38170b6e395369c315cfb72a1 | Java 8 源码、JDK 21 调用层次、重载、文档和注解 |
| apache/commons-lang | 578572c9d3563645fc76b41e8aba68a58c9ea42c | Java 8 主源码和测试源码可见性、链式调用与检查项复核 |

### 新工程的严格模式回放

按[第十轮复核条件](research/round10.md#复现盲测)准备独立工程、配置 SDK 和有序依赖。固定源码提交、语言级别、IDEA 构建号、模块及索引状态。把缓存与录制文件放到工程外。第一次只根据源码生成请求，先完成 IDEA 录制，再看 Rivo 的结果。用差异指导过的样本随后计作回归。

每份清单含 120 次文件检查、60 次符号查询与 30 次调用查询。文件诊断先逐条按原序比较，再以保留重复次数的多重集区分顺序差异、漏报与多报。对调用树另存完整分页，以核对第一次分页后才出现的候选、重复次数和调用位置。遇到异步缩进或不同检查器之间的顺序波动，保留首次结果并另测稳定值。

功能修改先在同一参考版本上确认行为，再用 REA 核对具体的入口、条件和数据流，并为反例和相邻路径补公共接口测试。性能修改使用 [strict_replay.py](../benchmarks/strict_replay.py) 在两个发布版之间逐请求校验整个 MCP 返回对象。任何未声明的工具错误、超时、未分析或被截断的诊断都应终止该轮测量。

单个功能先增加失败用例，再实现和验证。优先公共接口观察，不用替身返回固定的成功结果。

在已安装 JDK 21 和 Maven 的环境执行完整的源码修改验证。需要预先缓存 PetClinic 指定版本的 Spring Java Format 及依赖。可通过 RIVO_MAVEN_SETTINGS 与 RIVO_MAVEN_REPO 配置 Rivo 的 Maven 进程，外层验收使用命令行 mvn 的设置。

```sh
python3 -m tests.refactoring.corpus /path/to/fixtures --format --maven
```

脚本复制夹具，先预览并应用语义改名，然后批量清理导入和格式化，要求第二遍无差异，最后运行项目自己的构建与选定测试。带 --maven 的检查会执行可信样本的构建代码。

## JDK 8 验收

每项 JVM 功能都要保留 JDK 8 工程验收，按 [Java 8 指南](guides/java8.md) 检查工具隔离、SDK 源码、构建、运行和字节码。环境不具备依赖时须明确列出跳过的项目。

在 JDK 8、21 和 25 下运行 `cargo test --workspace --test workspace -- strict_launch:: operations:: run:: build::`。校验多个入口的类选择、资源可见性、编译失败的字段和位置、超时、字符边界和进程参数。使用 [实机对照流程](MCP_COMPATIBILITY.md#构建启动和终端) 采集独立的 JDK 8 编译及执行结果。参考实例的运行配置和输出目录会随执行改变，每次重新采集都需要新的空目录。

## JVM 覆盖率

在安装 JDK 以及 [覆盖率工具](guides/coverage.md) 后执行 `cargo test -p rivo-engine --test debugger coverage::`。比较 Trial.java 的行段、命中次数、分支、聚合以及过滤结果。另验证只读权限、无效 ID、进程等待超时、异步加载和重新打开工程。工具缺失时仅执行不依赖它们的测试。

## JVM 调试协议

分别用 JDK 8、21 和 25 的 java、javac 执行 `cargo test -p rivo-jdwp --test live`。样例使用仅本地的反向连接、不依赖 IDE。第一个测试从虚拟机启动事件到退出事件，核对类准备、代码位置、局部变量、步进和修改后的标准输出。第二个测试核对对象计数、实例、反向引用、静态与实例字段、数组、字符串和方法调用。没有 javac 时测试不会启动虚拟机。

运行 `cargo test -p rivo-engine --test debugger` 检查会话行为。安装 mcp==1.30.0 后，使用 `python3 -m tests.protocol.jvm_client target/debug/rivo` 验证外部 MCP 客户端在带空格的临时目录中启动、设置条件断点、修改变量、单步并确认程序的四行输出。

在 JDK 8、21、25 上运行 `cargo test -p rivo-engine --test debugger -- watches::`。使用 Watch 和 Range 检查自动显示无副作用、源文件变化、连续步进、跨帧、路径读写、构造器、重载、类型转换、数组和单项求值异常。非法数组与引用写入后读回原始内容，验证异常发生后会话仍可继续。与实机逐条对照的步骤见 [Java 调试](MCP_COMPATIBILITY.md#java-调试)。

内存测试在 HeapTrial 第 15 行采集空基线，第 18 行验证两个实例、字段分组、父节点及静态引用。与启用了内存代理的 IDEA 2026.3.1 比对了节点方向、树根、对象和类型句柄关联。测试不依赖具体对象 ID。

## 数据库与文件交换

`cargo test -p rivo-engine --test database` 在临时项目中验证权限、连接列表和本地文件。真实服务测试读取 RIVO_TEST_POSTGRES、RIVO_TEST_MYSQL、RIVO_TEST_MONGO、RIVO_TEST_REDIS、RIVO_TEST_ORACLE 中的测试连接 URL。未提供的后端将跳过。仅使用独立测试库，测试会建表、写入和删除自己生成的数据。URL 中的凭据应使用百分号编码，禁止使用生产连接或上传日志中的凭据。Parquet 和跨库测试还需设置 RIVO_DUCKDB。

[Oracle 用例](../crates/engine/tests/database/oracle.rs)分两档。只读连接 `RIVO_TEST_ORACLE` 检查版本、DUAL、中文、空值、RAW、日期、时间戳和查询分页。另设 `RIVO_TEST_ORACLE_FIXTURE` 才会在专用测试账号自己的 schema 下创建唯一命名的临时测试表，要求登录和建表权限及可用表空间配额。此账号无需 SYSDBA。运行 `cargo test --locked --workspace --test database -- oracle::`。用例检查建表后立即读取、结构发现、预览、导入前校验、默认值、主键冲突的行号和中途错误时的整批回滚。不要指向业务库。

并发 DDL 验收需要本地 PostgreSQL 测试库，角色具有创建 schema 的权限。将该库的独立连接地址放在 RIVO_TEST_POSTGRES_DDL 中，运行 `cargo test -p rivo-db-sql --test catalog`。[并发测试](../crates/db-sql/tests/catalog.rs)用 `pg_locks` 确认读取已被阻塞后再提交删表。覆盖失效的对象编号、缺失约束、缺失索引、连续四次替换同名表、第二次读取被锁定时取消和一直冲突直至尝试耗尽。只在自行创建的临时 schema 中写入，结束时清理。不配置该变量时跳过。

[分隔文件测试](../crates/engine/tests/database/sources/dialect.rs)通过 MCP 检查空分隔符、引用符、换行、只有表头、变长记录和预览快照。运行 `cargo test --workspace --locked --test database -- sources::dialect::` 无需外部数据库。配置隔离的 PostgreSQL 和 MySQL 后，另有[导入保护测试](../crates/engine/tests/database/import/dialect.rs)在真实表内核实预览不完整时写入行数为零。对照实机时使用独立的 `--workflow dialects` 和 `--workflow records` 工程。

[导入测试](../crates/engine/tests/database/import/locks.rs)和[驱动测试](../crates/db-sql/tests/locked_import)分别读取独立的 RIVO_TEST_POSTGRES_LOCKS 与 RIVO_TEST_MYSQL_LOCKS。只使用本机隔离的临时 rivolab 库。PostgreSQL 须能创建 schema、函数并停用系统外键触发器。MySQL 须能建表、创建触发器和执行 LOCK TABLES。测试用 MyISAM 检查非事务表拒写。两个测试账号均须能删除自己的临时表。不要提高日常应用账号权限。

```sh
cargo test --workspace --locked --test database --test catalog --test locked_import
```

观察会话在写入期间检查目标锁或正在执行的触发器，第三个连接尝试读表。取消或超时之后检查读者恢复、已写入的行数及约束状态。未提供上述变量时会跳过对应的实机验证。

在名为 rivolab 的空测试库中分别执行 [PostgreSQL 脚本](../tests/fixtures/database/postgres.sql) 和 [MySQL 脚本](../tests/fixtures/database/mysql.sql)。在 MongoDB 的 rivolab.people 中插入两个对象 `{"_id":1,"name":"Ada","active":true}`、`{"_id":2,"name":"小明","active":true}`。Redis 选择 0 号库，写入 `SET greeting 你好` 和 `HSET user:1 name Ada`。Oracle 连接需要有读取 dual 的权限。当前测试不保证不同版本和多节点环境表现一致。

## 影响分析与测试

通过 [影响分析指南](guides/impact.md) 的两个命令验证方法筛选和实际 JVM。选择集的反向依赖用 python3 -m tests.analysis.impact /path/to/fixtures 对照两版若依和 PetClinic。测试不依赖原项目的构建产物。

## Java 注解处理器

```sh
python3 -m tests.framework.processors /path/to/jars --jdk /path/to/jdk8 --binary target/debug/rivo
```

从 Maven Central 准备 org.projectlombok 的 lombok 1.18.48、lombok-mapstruct-binding 0.2.0，以及 org.mapstruct 的 mapstruct 和 mapstruct-processor 1.6.3，保留原文件名。脚本固定 4 个 SHA-256 摘要。仅运行这两种明确指定的处理器，使用临时目录中的小工程，验证字段引用计数、预览不写入、实际重命名、重复查找、原始及修改后的编译、类文件版本和程序输出。用 --jdk 指向 21 和 25 时通过 --release 8 指定目标。

## Spring Boot 自动配置

```sh
python3 -m tests.framework.boot /path/to/fixtures --repository "$HOME/.m2/repository"
JAVA_HOME=/path/to/jdk8 python3 -m tests.framework.boot_runtime --repository "$HOME/.m2/repository" --boot 2
JAVA_HOME=/path/to/jdk21 python3 -m tests.framework.boot_runtime --repository "$HOME/.m2/repository" --boot 4
```

两份脚本都可以用 --binary 指定可执行文件。第一份将若依 Java 8 和新版工程复制到临时目录，放入与各自版本相符的自动配置和 JDBC JAR，核对实际排除位置。第二份仅运行仓库内的 [Java 样例](../tests/fixtures/boot/Example.java)。请提前准备脚本 dependencies 列出的受信本地依赖，JDK 8 使用 Boot 2.5.15，Boot 4.1.2 使用 JDK 21 或 25。每组分别验证关闭、开启和未配置时的三个 Bean，收集真实容器结果并自动对比。

## Maven 本地类路径

```sh
python3 -m tests.framework.boot /path/to/fixtures --repository "$HOME/.m2/repository" --reactor
python3 -m tests.projects.maven_classpath /path/to/fixtures/RuoYi-Java8 \
  --repository "$HOME/.m2/repository" --log /private/compile.log
python3 benchmarks/maven.py /path/to/fixtures/RuoYi-Java8 --repository "$HOME/.m2/repository"
```

第一项直接读取原工程的传递依赖。第二项在本机逐模块对照 6 个 Java 模块的 JAR 相对路径集合。用已缓存依赖、受信工程的独立副本执行 `mvn --batch-mode --no-transfer-progress -o -X -Dmaven.test.skip=true compile` 获取包含 classpathElements 或 compilePath 的日志。只保留私有副本，调试日志可能含敏感信息，不能提交或分享。运行另一分支时替换工程路径和日志。基准用 100 次独立 MCP 调用分别验证依赖路径、自动配置和库类搜索。

给每个模块放入空白测试类并运行 `mvn --batch-mode --no-transfer-progress -o -X -DskipTests test-compile` 可另取测试编译类路径。对照脚本支持 `--classpath test`，识别 classpathElements 和 testPath。只在临时副本中修改测试源码。

```sh
JAVA_HOME=/path/to/jdk8 python3 -m tests.projects.maven_execution /path/to/fixtures/RuoYi-Java8 \
  --repository "$HOME/.m2/repository" --major 52
JAVA_HOME=/path/to/jdk21 python3 -m tests.projects.maven_execution /path/to/fixtures/RuoYi-Vue \
  --repository "$HOME/.m2/repository" --major 61
```

运行环境需要 Python MCP SDK、Maven 3 及两个受信样本已缓存的构建插件和依赖。脚本仅在临时工程中运行，写入离线选项。先编译原有控制器和 [测试入口](../tests/fixtures/jvm/ReactorProbe.java)，检查 class 版本，然后通过 MCP 构建和启动 Spring 容器，核对跨模块类和 MyBatis 资源，最后在条件断点暂停，修改局部变量并验证实际输出。

## Spring Cloud Gateway

```sh
JAVA_HOME=/path/to/jdk8 python3 -m tests.framework.gateway_runtime \
  --gateway /path/to/gateway-jars --repository "$HOME/.m2/repository"
python3 -m tests.framework.gateway_chain /path/to/fixtures
```

[实机对照](../tests/framework/gateway_runtime.py) 使用 Gateway Server 3.1.10、Spring Test 和 WebFlux 5.3.39、Reactor Core 3.4.41、Reactive Streams 1.0.4。将这五个 Maven Central JAR 按原文件名放入 gateway 目录，脚本会核对 SHA-256。其他 Spring Framework 5.3.39 组件、Boot 2.5.15、Jakarta Validation API 2.0.2 从指定本地仓库读取。使用真实的 Java 路由工厂、配置绑定和模拟 WebExchange，避免发送网络请求。以 JDK 8 及新版 JDK 的 --release 8 编译测试入口，核对四个过滤步骤和另外 22 个请求。

[链路验收](../tests/framework/gateway_chain.py) 复制两个若依样本，加入测试网关模块和本地服务名，再从入口路径核对下游服务、控制器、拦截器、三个调用节点与 Mapper SQL 的实际坐标。两项脚本均可用 --binary 选择构建版本。

## 方法签名重构

使用 [tests/refactoring/signature.py](../tests/refactoring/signature.py) 验证编译前后的运行输出、预览与应用一致性、文件变化数和字节码版本。JAVA_HOME 和 PATH 选择同一 JDK。分别在 JDK 8、21、25 下运行无参数和 --mixed 两种场景，混合项目使用独立的 RIVO_TOOLS_JAVA_HOME 及 RIVO_KOTLIN_HOME。它先按全名定位中文 Kotlin 方法，预览并改名，再修改 Java 方法签名，重编译并验证两种语言互相调用。

```sh
python3 -m tests.refactoring.signature
python3 -m tests.refactoring.signature --mixed
python3 -m tests.refactoring.signature --project /path/to/fixtures/RuoYi-Java8
```

--project 在临时副本上调用离线 Maven。JDK 8 使用 RuoYi-Java8，JDK 21 使用 RuoYi-Vue 和 spring-petclinic。确认若依接口、实现的注释与控制器实参顺序同步，PetClinic 只改一个重载，再运行三个测试类。环境不支持 Mockito 动态加载时，可在 Maven 的 argLine 中通过 -javaagent 显式加载该工程依赖的 mockito-core JAR。本轮使用 5.24.0。

## Java 8 Lambda

分别使用 JDK 8、21、25 运行 `python3 -m tests.refactoring.lambda_scope`。脚本使用 JAVA_HOME 的 javac 和 java，现代编译器选择 --release 8。检查七次改名、重载隔离、引用计数、原程序和修改后的真实输出以及全部 class 的版本。输入样本不需要第三方依赖。

### 提取局部变量

在仓库根目录使用 JDK 8、21、25 分别运行 `python3 -m tests.refactoring.variable`。可传入 `--binary target/debug/rivo`。脚本使用复制到临时目录的[Java 样例](../tests/fixtures/variable)，按只读预览、开发权限应用的顺序完成 16 次提取。用 javap 对照十次调用的类型描述符，检查两个 class 的主版本为 52，执行并比较输出。三版 JDK 都以 Java 8 为目标。

另可传入 `--project` 加本地若依或 PetClinic 工程目录。在副本中提取两处表达式，执行离线 Maven，核对类文件版本或测试报告。工具链设置与提取方法验收相同。

### 重载方法引用

使用相同的 JDK 矩阵执行 `python3 -m tests.refactoring.method_reference`。该命令按重载核对行号和歧义计数，逐个重命名，再用 javac、javap -v 和 java 检查版本 52、BootstrapMethods 中的六个静态或实例方法句柄及执行结果。行号测试保留同一行的两个引用。

[接口用例](../crates/engine/tests/analysis/functional/lambda.rs) 额外核对未知类型、同名字段和形参、接口继承、嵌套函数和加载 JDK 后的调用树。[依赖库用例](../crates/engine/tests/analysis/libraries.rs) 动态生成没有附加源码的 JAR，检查泛型返回类型、静态泛型方法和回调下游的三次调用。运行 `cargo test -p rivo-java-se` 复核内置表的所有方法签名、泛型解析边界及 API 版本掩码。

## Java 提取方法

[提取验收](../tests/refactoring/extract.py) 在工程副本上核实只读预览、输入顺序、输出类型和实际修改范围。独立样例用 javac 在修改前后分别编译、运行。用 JDK 8 直接编译，用 JDK 21、25 加 --release 8，核实字节码版本 52 及返回值、数组更新、对象状态、提前返回、泛型和受检异常。真实工程使用上一节的离线 Maven 环境和 JDK 选择。验收包含项目原有的格式校验插件。

```sh
python3 -m tests.refactoring.extract
python3 -m tests.refactoring.extract --project /path/to/fixtures/RuoYi-Java8
python3 -m tests.refactoring.extract --project /path/to/fixtures/RuoYi-Vue
python3 -m tests.refactoring.extract --project /path/to/fixtures/spring-petclinic
```

## Gradle JVM 工程

脚本会生成独立的三模块工程及带版本冲突的本地 Maven 仓库。JDK 8 需含 javac 和调试接口，Gradle 从 PATH 获取。调试测试使用 MCP Python SDK。分别以 8、21 和 25 作为项目 JDK，运行相同的 Java 8 工程。

```sh
export JAVA_HOME=/path/to/jdk8
export PATH="$JAVA_HOME/bin:/path/to/gradle/bin:$PATH"
export RIVO_JAVA_HOME="$JAVA_HOME"
export RIVO_TOOLS_JAVA_HOME=/path/to/jdk21
python3 -m tests.projects.gradle_execution
python3 -m tests.projects.gradle_execution --kts
python3 -m tests.projects.gradle_debugger
```

[构建测试](../tests/projects/gradle_execution.py) 核对四种作用域、冲突版本、源码附件、单独编译、上游输出、Java 9 API 拒绝、类版本、运行输出和缓存失效。--kts 使用 Kotlin DSL 及版本目录。使用 [调试测试](../tests/projects/gradle_debugger.py) 在无先前导入的情况下验证带空格的工程路径、条件断点、源文件坐标、修改局部变量和继续执行。

## Java API 跨版本核对

[tests/jvm/sdk_matrix.py](../tests/jvm/sdk_matrix.py) 在同一个 Java 文件中使用新旧重载、继承方法和不同版本加入的 API。8 使用真实 javac 1.8，9 至 25 使用 JDK 25 的 --release。Rivo 进程只接收 JDK 8 路径，按目标级别逐一核对诊断行。另在 [tests/doctor.rs](../tests/doctor.rs) 清空工具链路径，检查 Kotlin 调用、Java 构造器和继承方法。

```sh
python3 -m tests.jvm.sdk_matrix --java8 /path/to/jdk8 --compiler /path/to/jdk25
python3 -m tests.jvm.sdk_dispatch --java8 /path/to/jdk8 --compiler /path/to/jdk25
python3 -m tests.jvm.sdk_exceptions --java8 /path/to/jdk8 --compiler /path/to/jdk25
```

[tests/jvm/sdk_exceptions.py](../tests/jvm/sdk_exceptions.py) 按版本分别编译当前能解析的调用和未加入的 API，避免类型错误提前中止编译器的异常检查。Rivo 在原文件上一次完成检查。对照读取、复制、文件比较、Thread.sleep 的两个重载、编码、自动关闭和泛型供应器，逐个核实报错行、最低版本或受检异常全名。

[tests/jvm/sdk_dispatch.py](../tests/jvm/sdk_dispatch.py) 逐版编译一份带六组重载的源码，读取 javap 中的实际调用指令。依次改名后，再次编译并逐条检查方法名和参数描述符。每个版本验证 26 个调用点，覆盖交叉上界、数组、装箱、集合继承、null 和 StringBuilder、StringBuffer 自 Java 11 起新增的 Comparable 接口。传给 Rivo 的环境只包含 JDK 8。可用 `--releases 8 11 25` 单独复查分界版本。

`cargo test --workspace --locked --test overload_phases` 检查多个参数的选择顺序、仅修改工程版本后的缓存失效及旧快照隔离。`cargo test --workspace --locked --test analysis -- rename::dispatch::` 检查带注解的泛型上界、回调返回数组、模块间不同 Java 级别及改名前后的实际运行结果。

版本数据是 Rust 工具从编译器元数据中提取的可用性事实。更新方式及输入、输出摘要见[生成说明](../crates/java-se/data/README.md)。

## 嵌套调用中的 Java 重载

在项目 JDK 8、21、25 分别运行 `cargo test --workspace --test analysis -- rename::sdk_return rename::similarly_named`。验证嵌套 SDK 方法的返回值、项目同名类型优先级和改名后实际运行结果。版本元数据单独按[生成说明](../crates/java-se/data/README.md)检查。

## Java 重命名

在 JDK 8、21 和 25 下分别运行 `cargo test -p rivo-engine --test analysis -- rename:: strict_rename::`。检查 API 改名、Kotlin 和 Java 调用、预览与实际写入、启动配置和测试方法隔离。带真实 IDEA 的独立比较见[写入测试](MCP_COMPATIBILITY.md#文件编辑)。

## JVM 性能录制

```sh
cargo test -p rivo-engine --test debugger -- profiling::
python3 -m tests.jvm.profiling --jdk /path/to/jdk8 --binary target/debug/rivo --rotate
```

分别选用含 JFR 和 jfr 命令的 JDK 8、21 和 25。普通模式录制小样本，--rotate 在临时目录中记录足量文件写入，触发 JVM 分块。与 jfr summary 和 jfr print 对照块数、采样、分配权重、监视器、等待、暂停与行号。脚本还会检查运行权限、私有录制权限、配置参数和控制台输出隐藏、损坏文件、项目边界与清理。

在 Maven 运行测试中追加 --profile 可用真实多模块源码验证热点回溯。若依的启动探针会重复调用另一个模块的字符串格式化方法。目标为应用入口，受限于当前工程 JDK 的 JFR 能力。

## 工程搜索

```sh
cargo test --workspace --test workspace --test search -- search:: search_subtasks
python3 benchmarks/symbols.py ruoyi /path/to/RuoYi-Java8
python3 benchmarks/symbols.py spring /path/to/spring-framework
```

两组基准各有 10 个全名或限定名以及 5 个缩写或通配符。使用严格模式通过 stdio 调用，每次检查没有超时且前 50 项含目标文件。首轮预热后记录 150 次调用和服务内存。默认每次使用新缓存，可用 --cache 复用同一缓存。--literal 只运行前十个查询。独立实机对照见[工程搜索](MCP_COMPATIBILITY.md#工程搜索)。

## IDEA 模块构建

[tests/projects/idea_execution.py](../tests/projects/idea_execution.py) 创建 api、app、island 三模块工程。使用与 JAVA_HOME 一致的 PATH。先用 JDK 8 运行第一条命令，再切换至 JDK 21 或 25 运行第二条。脚本检查所有类的版本、命名启动与文件入口的可见类和资源、编译失败后的输出、源码排除、增量构建及部分文件构建。

```sh
python3 -m tests.projects.idea_execution --release 8
python3 -m tests.projects.idea_execution --release 17
```

用 `cargo test --workspace --locked --test idea --test workspace -- explicit_roots idea_modules::` 复查根目录、作用域和失败隔离。

在 Java 8、21、25 上运行 `python3 -m tests.projects.idea_libraries`。临时生成八个本地 JAR，验证项目库、模块内嵌库、递归目录、本地 Maven 缓存、源码归档导航、四种类路径和导出规则。将包含内联常量的依赖替换为长度相同的新版本并还原原有修改时间，复查启动输出。

[tests/projects/idea_debugger.py](../tests/projects/idea_debugger.py) 在只包含 IDEA 元数据的工程上验证严格 MCP 与增强模式。配置项目 JDK 8、21 或 25，独立的工具 JDK 21 和 Kotlin 发行版。用 --junit 指向 JUnit Console standalone 1.14.4。本地临时工程把 JUnit 作为仅测试可用的模块库。

```sh
python3 -m tests.projects.idea_debugger --binary target/release/rivo --junit /path/to/junit-platform-console-standalone-1.14.4.jar
```

脚本从空缓存调试 Java 入口，经过 Kotlin 调用和 Java 返回值，确认应用无法载入 JUnit。随后直接运行目标测试和 run_affected_tests。无关模块存在语法错误，未选中的测试会主动失败。检查已执行用例、所有类文件的版本和生产类文件是否复用。

## 符号搜索顺序

运行 `cargo test --workspace --locked --test workspace -- search::`，覆盖缩写开头与内部大小写、常量与字段排序、限定方法及跨星号查询。对八种模式分别查询完整结果和限定路径的前 1、2、3、5 条，验证顺序和截断标记。另用 [IDEA 采集与重放](MCP_COMPATIBILITY.md#工程搜索)区分命中集合、次序、截断和参考本身的波动。速度与内存使用 [benchmarks/symbols.py](../benchmarks/symbols.py) 在真实工程上测量。

## 受检异常候选筛选

`cargo test --workspace --test throws_filter --test generics` 覆盖 Java 8 的构造器、重载、可变参数、方法引用、未知类、泛型和不同版本快照。[checked_calls](../crates/java/examples/checked_calls.rs) 在实际工程的每个 Java 调用点独立运行完整的异常解析。若完整解析可以确定的受检异常被提前排除，命令会报告路径和行并失败。这里单独检验筛选器，完整解析的正确性另用编译器和 IDEA 样例验证。

```sh
cargo run --locked --release -p rivo-java --example checked_calls -- /path/to/project
```

### 依赖 JAR 的实时诊断

```sh
cargo test --workspace --locked --test analysis -- dependency_checks::
python3 -m tests.projects.binary_diagnostics
```

[公开工具用例](../crates/engine/tests/analysis/dependency_checks)在工程外用 javac 编译 Java 8 库，只把 JAR 放入项目。测试重载、泛型异常替换、跨类链式调用、静态和通配导入、内部类、IDEA 模块和测试源码隔离、改动验证、多个 JAR 含同名类时的依赖顺序切换以及原路径替换 JAR 后的诊断。另用 [IDEA 与 javac 对照组](MCP_COMPATIBILITY.md#只有字节码的-java-8-依赖)核对 54 个独立文件。同一进程的普通符号查询不能包含补入的声明。

[类路径对照](../tests/projects/binary_diagnostics.py)在临时目录构造 class 主版本 52 的五个本地依赖。按 Maven 和 Gradle 分别生成生产与测试的 javac 参照文件，在不可见依赖的位置保留空行。Rivo 检查的每个文件均包含全部调用，验证受检异常行号和类型，交换批量处理顺序再测一遍。脚本需要 JAVA_HOME 指向 JDK，Gradle 部分还需已安装的 Gradle。只运行一个模型可传 `--model maven` 或 `--model gradle`。Gradle 的离线同步限于脚本生成的临时工程，诊断使用只读模式。

### SDK 运行时和调用方

在 JAVA_HOME 分别指向 JDK 8、21、25 的环境运行。测试会检测 rt.jar、jmods 或 lib/modules。确认本机 JDK 至少含一种运行时，缺少 SDK 时的跳过不作为验证结果。

```sh
cargo test --locked -p rivo-engine --test analysis -- calls:: exceptions:: dependency_checks:: documentation:: libraries::
cargo test --locked --test stdio -- sdk_calls::
cargo test --locked -p rivo-classpath --lib -- calls::platform::
python3 benchmarks/call_hierarchy.py --sdk --rounds 20
```

[接口测试](../crates/engine/tests/analysis/calls/sdk.rs)检查工程调用方、SDK 内部调用方、增强模式隔离、泛型实现、treePath 和两页结果。[独立服务测试](../tests/stdio/sdk_calls/mod.rs)用[独立的构建代码](../tests/stdio/sdk_calls/fixture.rs)调用 javac 和 jar 生成两版最小 SDK。替换 src.zip 时保持运行时归档不变，验证读取新增调用方、旧缓存失效及缺少工具类时的可见性。检查桥接分派、父类提供实现、同文件非同名类、构造器的合成参数、finally 复制、普通查询延迟建表、重启复用、损坏恢复和同路径替换。测试归档不运行项目代码。归档读取测试还覆盖接收端取消、无数据时的读错误和解析异常后的重试。名称表和调用记录测试检查 UTF-8 边界、缓存往返和每条记录的内存上限。

还可在 JDK 21 上用 jlink 生成不带源码或模块归档的压缩镜像。在新临时目录中执行，输出目录应尚不存在。

```sh
"$JAVA_HOME/bin/jlink" --add-modules java.base,jdk.compiler --compress=zip-6 --strip-debug --no-header-files --no-man-pages --output "$PWD/mini"
RIVO_JAVA_HOME="$PWD/mini" cargo test --locked -p rivo-engine --test analysis -- calls::sdk::
```

## Java 8 空值检查和方法契约

```sh
cargo test --workspace --locked --test analysis -- java_inspections::
cargo test --workspace --locked --test generics
cargo test --workspace --locked --test type_annotations --test overload_phases
python3 tools/compat/check_nullability.py --java-home "$JDK8_HOME"
python3 benchmarks/inspections.py fixtures/RuoYi-Java8 --files 266
```

[公共接口用例](../crates/engine/tests/analysis/java_inspections)用临时的 Java 8 工程核对单文件和批量响应，覆盖 UTF-16 列号、抑制、级别过滤、别名失效、短路、提前返回、循环、拆箱、SDK 静态字段和链式调用。[契约声明](../tests/fixtures/inspections/contracts)使用 native 声明隔离方法体推断，只用于静态分析。负例包括同名注解、参数数量不符、未支持的契约和单向蕴含。

[对照说明](MCP_COMPATIBILITY.md#java-空值检查)中的五组样例应分别生成和捕获，请勿在已有目录中覆盖参考结果。运行 [逐条比对](../tools/compat/check_inspections.py) 时默认选 warning 批次。每条提示的路径和完整内容都需要相等，同一条出现多次会保留出现次数。可用 --minimum strong_warning 或 --minimum error 重复验证。超时、跳过和截断都使逐条比对失败。

[真实项目基准](../benchmarks/inspections.py)以相同文件顺序执行两轮 MCP 检查。完整结果、文件数量和顺序均须稳定。--report 会记录源码行，仅在受控本地路径使用。该基准检查结果一致性，不能证明每一条警告均正确。

[Java 8 空值执行对照](../tools/compat/check_nullability.py)使用指定 JDK 的 javac 编译样例，检查每个 class 的主版本为 52。JDK 9 及以上使用 --release 8。脚本在独立的临时目录运行严格与增强模式，执行三条可复现空指针的样例及相应安全输入。使用 JDK 8、21 和 25 分别运行，避免只靠新编译器指定旧目标。

可选的 --classpath 接受一组受信任的本地依赖，会执行其中的代码。验证环境使用 JSpecify 1.0.0、JetBrains annotations 17.0.0、Spring Core 5.3.39、AssertJ Core 3.27.7、JUnit Jupiter API 5.14.4、JUnit Platform Commons 1.14.4、OpenTest4J 1.3.0 和 API Guardian 1.1.2。参数取值是所在平台的类路径字符串。该轮使用真实依赖替换测试声明，仅保留旧版 Spring 缺少的 Contract 注解声明。[运行入口](../tests/fixtures/inspections/NullInputRunner.java)传入 null，逐例核对正常返回或抛出的异常。

### Java 8 重复读取与空值

[字段读取工程](../tools/compat/inspections/getter_cases.py)使用 35 个调用文件、一个真实的 [Holder](../tests/fixtures/inspections/getters/Holder.java) 和三个最小注解声明。用 `--getters` 分别生成项目和采集 IDEA 结果。运行 [check_nullability.py](../tools/compat/check_nullability.py) 时会用指定 JDK 编译为 Java 8 字节码，再通过兼容和增强模式检查源文件。13 个失败输入逐个核对异常类型、源码文件、方法和行号，另有 6 个正常输入核对退出码。仅看进程是否非零不足以证明发生了空指针异常。

* [路径与副作用](../crates/engine/tests/analysis/java_inspections/guarded_reads.rs)覆盖本地别名、显式赋值、可变字段、volatile 读取、短路判断、三元表达式、循环、Lambda 和重复条件。
* [同名和长参数列表](../crates/engine/tests/analysis/java_inspections/common_names.rs)在 310 个无关类中声明相同方法，移除再恢复实际目标上的注解，验证缓存失效。另用 71 个实参检查第 71 个参数的非空约束和返回值契约。
* [反射方法](../crates/engine/tests/analysis/rename/reflection.rs)、[二进制类名](../crates/engine/tests/analysis/rename/class_lookup.rs)和 [Spring 属性名](../crates/engine/tests/analysis/java_inspections/spring_reflection.rs)分别验证确定引用、普通字符串对照、重载歧义拒绝和未使用声明检查。`--call-reflection-details` 为反射参数增加 16 个实机对照请求。

### Java 8 赋值检查

[赋值样本](../tools/compat/inspections/assignment_cases.py)和其他 Java 检查共用[命令行选项表](../tools/compat/inspections/__init__.py)。为 sample.py 和 compare.py 指定 `--assignments`，按[检查对照流程](MCP_COMPATIBILITY.md#java-空值检查)采集或重放。check_inspections.py 按完整问题记录计数，比较中保留重复提示。

`tools/compat/check_nullability.py` 也会编译这组 78 个 Java 文件和[执行验证程序](../tests/fixtures/inspections/AssignmentRunner.java)，校验 class 主版本 52，实跑 16 条分支、异常、循环、自增、参数及捕获场景，并分别检查严格和增强模式的提示数量。MCP 级回归见[赋值测试](../crates/engine/tests/analysis/java_inspections/assignments.rs)，覆盖词法作用域、UTF-16 列、检查等级和抑制范围。

### Java 8 调用结果

[返回值样例](../tools/compat/inspections/result_cases.py)使用 `--results` 生成与比对。88 个文件分别比较单文件问题，并按三个级别分批查询，共 115 次调用。与[其他检查](../tools/compat/check_nullability.py)一起使用 javac 验证时，按文件名和出现次数核对 `IgnoreResultOfCall`，包含应保留的副作用、解析失败分支和同名用户类型。

[类型解析测试](../crates/java/tests/platform_calls.rs)验证单维、二维和基本类型数组，检查不可用的 `Arrays.stream(byte[])`、可变参数、块级同名类和捕获变量。[导航测试](../crates/engine/tests/analysis/calls/sdk.rs)用同一个 JDK 8 工程检查调用树与 SDK 声明，附加源码时核对方法所在文件。[检查测试](../crates/engine/tests/analysis/java_inspections/discarded.rs)核对方法名、级别、目标类型、显式契约和抑制名称。

### Java 8 断言库对照

使用与上文执行验证相同的八个 JAR。将本地 Java 类路径放入 `CP`。参考工程与源码声明工程分开生成，[校验清单](../tests/fixtures/inspections/libraries/reference.sha256)给出文件名和内容哈希。验证只使用已有的文件，不下载或提交依赖。用相同的 JDK 8 和 IDEA 版本采集，每次采集使用新的输出目录。

```sh
python tools/compat/sample.py /tmp/rivo-assertions --assertion-libraries --classpath "$CP"
python tools/compat/compare.py /tmp/rivo-assertions /tmp/rivo-assertion-run --assertion-libraries --port "$PORT"
```

重放时去掉端口参数。共 75 个文件，99 次请求。运行 `tools/compat/check_nullability.py --classpath "$CP"` 会另外在临时目录生成二进制依赖工程，检查严格模式和增强模式下正常返回、传错对象、条件执行以及重写变量的情况。[工作区端到端测试](../crates/engine/tests/analysis/dependency_checks/assertions.rs)用独立的 javac 进程编译最小库，丢弃源码依赖，只挂载生成的 JAR。

### Java 8 编译依赖的注解

使用带 javac 的 JDK 8 并设置 JAVA_HOME。下列[工程](../tools/compat/inspections/binary_annotations.py)在临时目录编译[注解和库](../tests/fixtures/inspections/binary)，确认每个类文件的主版本为 52，工程本身只引用 JAR。运行参考端采集时先将 IDEA MCP 指向生成的目录。

```sh
python tools/compat/sample.py /tmp/rivo-abi --sdk temurin8 --binary-annotations
python tools/compat/compare.py /tmp/rivo-abi /tmp/rivo-abi-run --binary-annotations --port "$PORT"
python tools/compat/compare.py /tmp/rivo-abi /tmp/rivo-abi-run --binary-annotations
python tools/compat/check_nullability.py --binary target/release/rivo --java-home "$JAVA_HOME"
```

46 个文件覆盖运行时可见与不可见注解、重载、布尔契约、类型路径和返回值检查。两种模式分别核对每个检查项对应的文件和出现次数。[公共接口测试](../crates/engine/tests/analysis/dependency_checks/annotations.rs)还覆盖同名自定义注解、嵌套注解数组、不公开的实例成员与抑制。库中的 native 方法仅声明签名，验证时不调用。

### Java 8 类文件文档

使用 Temurin 8u514 生成三个独立工程。下列命令每次只操作一个工程，`SUITE` 可取 `annotation-docs`、`metadata-docs`、`hidden-contract-docs`。先生成工程，然后用相同的 JDK 在 IDEA 中打开，等待索引就绪再运行带端口的命令。只读重放使用最后一行。

```sh
SUITE=annotation-docs
python tools/compat/sample.py "/tmp/$SUITE" --sdk temurin8 "--$SUITE"
python tools/compat/compare.py "/tmp/$SUITE" "/tmp/$SUITE-run" "--$SUITE" --port "$PORT"
python tools/compat/compare.py "/tmp/$SUITE" "/tmp/$SUITE-run" "--$SUITE" --check
```

[测试库](../tests/fixtures/navigation/annotations)包含布尔值、六种数值类型、字符、中文、空字符和补充平面字符串，另有显式与推断注解、数组、嵌套泛型、通配符及可变参数。对比省略注解类型、提供带或不带 `@Documented` 的声明。[工作区测试](../crates/engine/tests/analysis/dependency_checks/binary_docs.rs)通过 MCP 工具入口调用，在三个 JDK 下分别编译目标为 Java 8 的库。

## 跨工具工作流

在安装了 Python MCP SDK 的环境运行下列步骤。使用独立的临时目录和专门的 IDEA 配置，参考端只在回环地址监听。请先按[对照环境说明](MCP_COMPATIBILITY.md)配置名为 temurin8 的项目 JDK。

```sh
python tools/compat/check_workflows.py
python tools/compat/sample.py /tmp/rivo-paging --workflow paging
# 用上一步生成的工程启动 IDEA 的隔离 MCP 服务，PORT 指向该服务。
python tools/compat/compare.py /tmp/rivo-paging /tmp/rivo-results --workflow paging --port "$PORT"
python tools/compat/compare.py /tmp/rivo-paging /tmp/rivo-results --workflow paging --binary target/release/rivo
```

[工作流目录](../tools/compat/workflows)包含 threads、paging、depth、coverage、branches、scope、changes、data、sources、dialects、records、inspections、conversion、migration 和 host。每组用新的工程和结果目录。检查脚本验证 15 个工作流中 522 个请求的输入结构及对前序输出的引用。运行时两个服务器各自创建会话和结果编号。回放会校验原始请求，在新工程中执行 Rivo，保留参考数据不变。错误、动态编号、列表次序和其他值差异分开报告。结果目录含机器路径，不要提交。

转换组用 `python tools/compat/sample.py /tmp/rivo-conversion --workflow conversion --kotlin-stdlib "$RIVO_KOTLIN_HOME/lib/kotlin-stdlib.jar"` 创建工程，后续调用 compare.py 时只需选择 `--workflow conversion`。仅配置 Kotlin facet 时，IDEA 2026.3.1 会拒绝转换。该样例将标准库作为模块依赖，重放时将同一份 JAR 复制给 Rivo。调试组按字段比较动态编号，保留当前会话和会话列表的对应关系、重复对象的引用关系及字段实际值。

[迁移组](../tools/compat/workflows/migration.py)使用相同的标准库配置和新的工程目录，将上述两条命令的工作流都换成 `migration`。分四批转换 35 个 Java 8 类型，覆盖条件表达式、数组、局部类型推断、属性、纯静态类和重写关系。每批调用后读取生成的文件，最后读取未迁移的 Java 调用方，共 40 次请求。关闭外部修改用于验证原始调用是否还能编译。

[接口测试](../crates/engine/tests/kotlin/conversion/interop.rs)在迁移前后运行同一份 Java 调用方，比较输出，并分别验证允许和禁止外部修改时的 Kotlin 调用方。重点包括 `null` 可达分支、整数溢出边界、同名参数、重载重写、同包自定义 `Math` 与 setter 嵌套调用。复现命令见[迁移指南](guides/conversion.md#验证和边界)。

深栈组使用 [Deep.java](../tests/fixtures/jvm/Deep.java) 和 [Mutual.java](../tests/fixtures/jvm/Mutual.java) 验证 522 帧直接递归和 1,202 帧相互递归。scope 额外验证同包、跨包和无匹配类情况下的行号与统计。sources 包含 1,204 行数据，检查首次取样和后续取样的独立窗口。

这些工作流会在样例工程内执行应用、脚本和文件修改。data 仅测试隔离工程里的离线配置、无效连接和本地文件。实库读写、锁和取消请另跑数据库集成测试。调用方须按需启用写入权限，不能为了对齐错误消息放宽权限。

## Java 8 声明、控制流与字符串

[独立检查脚本](../tools/compat/check_style.py)用指定的 JDK 编译临时工程，验证每个类文件的主版本为 52。它会分别通过严格和增强模式调用 `lint_files`，检查是否遗漏文件、超时、截断、产生意外编译错误，以及选定规则的数量。样例包含故意不会退出的循环，脚本只编译和分析这些源码。脚本不会执行它们。

```sh
cargo build --locked --release --bin rivo
python3 tools/compat/check_style.py --java-home "$JDK8_HOME"
python3 tools/compat/check_style.py --java-home "$JDK21_HOME"
python3 tools/compat/check_style.py --java-home "$JDK25_HOME"
```

实测 Temurin 8u514、21.0.13 和 25.0.5 均通过。后两者使用 `javac --release 8`。每轮共 22 组、1,276 个样例，生成 1,377 个 Java 8 类文件。可用 `--suite` 选择下表中的一组或多组。

| 选项 | 样例 | Java 8 类文件 | IDEA 请求 |
|---|---:|---:|---:|
| `style` | 63 | 63 | 84 |
| `declaration-edges` | 41 | 48 | 56 |
| `control` | 51 | 52 | 69 |
| `statements` | 46 | 47 | 61 |
| `loops` | 46 | 46 | 61 |
| `strings` | 66 | 70 | 87 |
| `string-edges` | 69 | 78 | 90 |
| `casts` | 46 | 47 | 61 |
| `cast-contexts` | 37 | 38 | 49 |
| `results` | 88 | 91 | 115 |
| `discarded-chains` | 36 | 41 | 48 |
| `return-contracts` | 78 | 88 | 102 |
| `assertion-results` | 36 | 44 | 48 |
| `write-only` | 64 | 65 | 85 |
| `empty-containers` | 87 | 90 | 114 |
| `container-flow` | 73 | 75 | 97 |
| `collection-usage` | 63 | 65 | 84 |
| `logpoints` | 60 | 61 | 78 |
| `logpoint-contexts` | 73 | 74 | 97 |
| `entry-signatures` | 59 | 59 | 77 |
| `member-checks` | 50 | 81 | 65 |
| `construction` | 44 | 54 | 59 |

[集合测试](../crates/engine/tests/analysis/java_inspections/containers.rs)分别检查局部空状态和生命周期内的读写关系。分支、循环、别名、集合视图和未知方法均有对照。[声明测试](../crates/engine/tests/analysis/java_inspections/declarations.rs)检查 Java 8 入口、输出流、末尾返回和抑制范围。[成员测试](../crates/engine/tests/analysis/java_inspections/declarations/members.rs)检查重载、声明可见性、委托、函数接口和嵌套访问。额外的同名源文件只参与编译与索引，不增加请求数。

[转换测试](../crates/engine/tests/analysis/java_inspections/casts.rs)经 `lint_files` 核对诊断位置、文本、抑制范围、严重级别和必须保留的转换。原始 `Map`、含通配符的反射构造器和类型变量数组各有一个删除转换后 javac 拒绝编译的对照。常规数组向上转换删除后仍可编译。三套 JDK 均以 Java 8 语义验证。

[调用副作用测试](../crates/engine/tests/analysis/java_inspections/effects.rs)覆盖跨文件读取和同名重载、局部遮蔽、构造期间暴露自身、实例写入、静态和 volatile 字段、外部文件操作、别名、闭包捕获和返回值消费。真实 AssertJ 的对照独立运行，见[断言库对照](#java-8-断言库对照)。

完整响应对照需要先在隔离的 IDEA 中打开下方生成的临时工程，使用项目 JDK 8 并等待索引完成。按组更换目录和选项，使用相同的 `SUITE` 生成、采集并回放。最后两条命令可以在参考端关闭后运行。请将包含机器路径的原始结果保存在仓库之外。

```sh
SUITE=declaration-edges
python3 tools/compat/sample.py "/tmp/rivo-$SUITE" --sdk temurin8 "--$SUITE"
python3 tools/compat/compare.py "/tmp/rivo-$SUITE" "/tmp/rivo-$SUITE-run" "--$SUITE" --port "$PORT"
python3 tools/compat/compare.py "/tmp/rivo-$SUITE" "/tmp/rivo-$SUITE-run" "--$SUITE" --check
python3 tools/compat/check_inspections.py "/tmp/rivo-$SUITE-run" --details
```

[解析测试](../crates/syntax/tests/identifier_escapes.rs)核对 Unicode 转义的原始范围和 UTF-16 列号。[局部类测试](../crates/java/tests/platform_calls.rs)在两个并列代码块里分别验证同名泛型父类的不同实参。[重构测试](../crates/engine/tests/analysis/rename.rs)核对混合写法的声明与引用，并确认字符串和注释未被修改。

## 构造器、同名方法与源码附件

运行 [MCP 调用测试](../crates/engine/tests/analysis/calls)时，分别将 `JAVA_HOME`、`RIVO_JAVA_HOME` 和 PATH 首项指向同一份 JDK 8、21、25。JDK 8 专属用例需要完整的 `src.zip` 和 `jre/lib/rt.jar`。只装运行环境时无法覆盖源码附件分支。

```sh
cargo test --locked --workspace --test analysis -- calls:: --test-threads 2
```

三组[独立对照工程](../tools/compat/calls)的选项为 `--call-ctor-cross`、`--call-ctor-origins`、`--call-ctor-identity`。分别创建新的空目录，使用项目 JDK 8。下例中参考端需要在第一次 compare 前打开生成的项目，完成索引并启用 `analyze_calls`。

```sh
SUITE=call-ctor-identity
python3 tools/compat/sample.py "/tmp/$SUITE" --sdk temurin8 "--$SUITE"
python3 tools/compat/compare.py "/tmp/$SUITE" "/tmp/$SUITE-run" "--$SUITE" --port "$PORT"
python3 tools/compat/compare.py "/tmp/$SUITE" "/tmp/$SUITE-run" "--$SUITE" --binary target/release/rivo
```

`identity` 会交换同名方法和构造器在调用者中的出现顺序。核对完整的 `treePath`、调用次数、子节点内容和再次展开的结果。[双模式回归](../crates/engine/tests/analysis/calls/identity.rs)另外检查先分组再分页，并确认增强模式仍可分别展开两个声明。

[调用结果核对工具](../tools/compat/check_calls.py)逐次核对树内容、错误和客户端状态。只有候选项和显示说明成对相同且重复次数相同时，才会归为仅候选顺序不同。默认仅报告各类数量。可以加 `--require exact` 要求完全一致，或加 `--require same-candidates` 仅容许候选顺序差异。传入多个回放结果目录会汇总数量。

```sh
python3 tests/protocol/call_comparison.py
python3 tools/compat/check_calls.py "/tmp/$SUITE-run" --details
```

## 接口继承、匿名回调与 JDK 8 候选

在上述三个 JDK 环境下重复执行下面的工作区测试。保留完整 JDK 8，其他版本的成功不能代替只在 JDK 8 上运行的源码附件分支。

```sh
cargo test --locked --workspace --test analysis -- calls:: rename::anonymous:: rename::inherited_types:: --test-threads 2
```

* [继承类型](../crates/engine/tests/analysis/rename/inherited_types.rs)用同名重载和泛型接口测试改名前后的编译与执行。另逐文件核对构造器、类字面量、静态字段、通过子类名访问的多层成员类型，以及关闭自动改名后的变量名。菱形继承同一声明时只记录一次。两份不同声明产生歧义时，检查两个候选和磁盘原文。
* [匿名回调](../crates/engine/tests/analysis/rename/anonymous.rs)检查外部变量捕获、匿名类自己的字段、枚举常量体和同名兄弟实现。回放选项为 `--call-anonymous`、`--call-anonymous-targets`。
* [归档候选](../crates/engine/tests/analysis/calls/candidates)使用编译后的库和 JDK 8 源码附件核对嵌套类型、覆写链和缩写筛选。回放选项为 `--call-archive-members`、`--call-suffix`、`--call-fragments`、`--call-acronyms`。每个选项用独立的工程和结果目录，命令同构造器部分。
* [资源管理](../tools/compat/calls/resources.py)、[多层覆写](../tools/compat/calls/chains.py)和[反射查找](../tools/compat/calls/reflection.py)使用 `--call-resources`、`--call-chains`、`--call-reflection`。同时比对调用方向、调用次数、限定的接收者、仅有方法引用时的路径、`getMethod` 和 `getDeclaredMethod` 的差异。
* [SDK 反射](../tools/compat/calls/sdk_reflection.py)使用 `--call-sdk-reflection` 检查同名接口、RMI 存根、数组、基本类型和资源释放。[接口测试](../crates/engine/tests/analysis/calls/sdk/reflection.rs)覆盖 JDK 8 的 rt.jar、现代 jmods 和只有 lib/modules 的模块镜像。[字节码测试](../crates/classpath/src/classfile/reflection/tests.rs)检查截断、错误常量和来自另一分支的类值。
* [纯源码调用方](../tools/compat/calls/sdk_sources.py)使用 `--call-sdk-sources`，验证 JDK 8 的源码入口、实际运行时类型和逐层展开。[长签名](../tools/compat/calls/long_signatures.py)与[默认包](../tools/compat/calls/unnamed.py)分别用 `--call-long-signatures` 和 `--call-unnamed` 验证参数省略、重载、嵌套构造器及路径。
* [裸名称](../tools/compat/calls/unqualified.py)、[字母对](../tools/compat/calls/pairs.py)和[候选数量](../tools/compat/calls/window.py)分别用 `--call-unqualified`、`--call-pairs` 和 `--call-window`。用 `--call-fields` 改变字段在候选中的位置，检查筛选方法前的名额分配。按序比较候选，并另外按集合核对漏项和重复项。带限定名的查询验证范围隔离。
* [初始化器](../tools/compat/calls/sdk_initializers.py)和[字段路径](../tools/compat/calls/field_readers.py)分别使用 `--call-sdk-initializers`、`--call-field-readers`。用 [Java 8 样例](../tests/fixtures/navigation/initializers)比较多重构造器、静态块、嵌套字段、读写和连续路径。再用[独立进程](../tests/stdio/sdk_calls/initializers.rs)将同一份源码编译成 SDK 并重启。移去附件后仅验证字节码能证明的调用。
* [继承分支](../tools/compat/calls/siblings.py)使用 `--call-siblings`。对照 `m()`、`this.m()`、`super.m()` 及显式变量接收者，再用[编译后的样例](../tests/stdio/sdk_calls/dispatch.rs)核对。用 `--call-raw-types` 对照[原始类型](../tools/compat/calls/raw_types.py)、有界变量、继承和重载，用 `cargo test --locked -p rivo-java --test overload_phases` 验证泛型父接口。
* [SDK 分页](../tools/compat/calls/sdk_pages.py)使用 `--call-sdk-pages` 在独立工程里查询七个方法，每页最多 500 个调用方。先运行 `python3 tools/compat/check_calls.py <结果目录>` 核对原始响应，再用 `python3 tools/compat/check_call_pages.py <结果目录>` 检查重复、偏移和总数，分别报告遗漏、多余、位置与次数差异。
* [更新归档](../crates/engine/tests/analysis/calls/candidates/archives.rs)在同一进程里新增源码并更换 JAR，逐次核对候选名称、个数和最终声明路径。另用 `python3 benchmarks/call_hierarchy.py --bin target/release/rivo --rounds 20 --max-p95-ms 5` 检查小工程预热后的响应时间。
