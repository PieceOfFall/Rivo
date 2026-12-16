# Rivo

轻量的无头 JVM 开发工具。命令行、MCP stdio、Streamable HTTP 和旧版 SSE 使用同一个项目与权限模型。开发版本，请查看 [功能状态](docs/PROGRESS.md) 后选择工具。

## 本地运行

需要 Rust stable（Edition 2024）和 C 编译器。Git 工具使用系统 Git。普通文件和索引操作不启动 Java。[工程搜索](docs/guides/search.md)支持驼峰缩写、限定名称及路径过滤。开发 Java 8 项目时，可单独[配置项目 JDK 和工具运行时](docs/guides/java8.md)。

```sh
cargo build --release --locked
target/release/rivo --root /path/to/project doctor
target/release/rivo --root /path/to/project tools
target/release/rivo --root /path/to/project search --mode file '*.java'
target/release/rivo --root /path/to/project call read_file '{"file_path":"pom.xml","offset":1,"limit":25}'
```

## 使用 Linux 开发包

同一目录保留下载的 .tar.gz 文件与对应的 .sha256 校验文件。解压后进入包目录即可运行 bin/rivo。最低系统要求取决于构建机的 glibc。包中包含对应版本源码、文档、内部校验清单和 build.json。外部运行时与数据库服务需按使用场景单独配置。打包和验证方法见[贡献指南](CONTRIBUTING.md)。

```sh
sha256sum -c rivo-*-linux-x86_64.tar.gz.sha256
tar -xzf rivo-*-linux-x86_64.tar.gz
cd rivo-*-linux-x86_64
sha256sum --quiet -c SHA256SUMS
bin/rivo --version
bin/rivo --root /path/to/project --enhanced call understand_project '{}'
```

## MCP 客户端

将以下路径改成绝对路径。新项目默认只读。重复传入 `--root` 可运行多项目服务，多个根目录时工具参数中指定 `projectPath`。

```json
{
  "mcpServers": {
    "rivo": {
      "command": "/absolute/path/to/rivo",
      "args": ["--root", "/path/to/project", "mcp"]
    }
  }
}
```

`rivo --root /path/to/project serve` 默认仅监听本机。Streamable HTTP 位于 `http://127.0.0.1:6432/stream`，兼容别名为 `/mcp`，旧客户端使用 `/sse`。设置 `RIVO_TOKEN` 后客户端需要发送 Bearer 令牌。开发和自主模式启动 HTTP 必须设置令牌。请勿向公网暴露开发服务。

| 选项 | 行为 |
|---|---|
| `--profile read-only` | 默认，只读查询 |
| `--profile development` | 允许受信工程的文件修改、构建和运行 |
| `--allow-shell` | 额外允许开发模式执行任意终端命令 |
| `--allow-database-write` | 授权受信工程使用支持的数据库写操作，默认关闭 |
| `--profile autonomous` | 授权自主运行，包含任意命令 |
| `--enhanced` | 加入 Rivo 专有工具，支持结构化结果 |
| `--router-only` | 仅公布 execute_tool，按参数路由 |
| `--allow-tools read_file,search_text` | 仅允许列出的工具。与路由模式组合时仍检查真实目标 |

文件接口限制在配置的根目录内。终端命令与构建脚本拥有启动服务的系统用户权限。它们能读写项目以外的文件。只在受信工程开启，处理外部仓库时使用隔离账户或容器。

## 源码导航

Rivo 用 [Cargo 工作区](Cargo.toml) 把各个 Rust 包编译成一个 `rivo` 可执行文件。根目录 [src/main.rs](src/main.rs) 处理命令行参数、启动和输出。[crates/](crates) 下的每个包都有自己的 `Cargo.toml` 和 `src/`。完整分工见[代码地图](docs/ARCHITECTURE.md#代码地图)。

以 MCP 请求 `analyze_calls` 为例，可以沿着以下路径阅读代码。

1. [MCP 服务](crates/mcp/src) 接收请求，把工具调用交给 [Engine](crates/engine/src/lib.rs) 校验权限、选择工程。
2. [代码导航工具](crates/engine/src/tools/code/navigation.rs) 解析方法名、调用方向和深度。
3. [类路径模块](crates/classpath/src/calls) 选出目标声明，按需读取依赖和 SDK。[Java 调用树模块](crates/java/src/resolve/hierarchy) 遍历调用关系并处理分页。
4. [接口测试](crates/engine/tests/analysis/calls) 检验工具返回的调用树，[IDEA 对照用例](tools/compat/calls) 用相同工程比较行为，[性能基准](benchmarks/call_hierarchy.py) 测量调用开销。

## 开发

* [模块与依赖方向](docs/ARCHITECTURE.md) · [Maven 本地依赖](docs/guides/maven.md) · [Gradle 工程](docs/guides/gradle.md) · [IDEA 模块工程](docs/guides/idea.md) · [MCP 兼容基线](docs/MCP_COMPATIBILITY.md) · [脚本检查](docs/INSPECTION_KTS.md) · [JVM 覆盖率](docs/guides/coverage.md) · [JFR 性能分析](docs/guides/profiling.md) · [调试](docs/guides/debugging.md) · [Java 转 Kotlin](docs/guides/conversion.md) · [数据库](docs/guides/database.md) · [Spring 与 MyBatis](docs/guides/spring.md) · [注解生成代码](docs/guides/annotations.md) · [变更影响及测试](docs/guides/impact.md) · [工程概览与上下文](docs/guides/context.md)
* [Java 文件检查](docs/guides/inspections.md) · [Java 改名、提取变量、提取方法与调整签名](docs/guides/refactoring.md) · [产品约定](docs/PRD.md) · [路线图](docs/ROADMAP.md) · [测试策略](docs/TEST_STRATEGY.md)
* [主机集成与 Chrome DevTools CLI](docs/guides/integrations.md) · [贡献指南](CONTRIBUTING.md) · [性能预算](docs/PERFORMANCE.md)
