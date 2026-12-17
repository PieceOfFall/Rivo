# 端到端测试

从仓库根目录执行测试。Cargo 负责 Rust 集成测试，Python 模块用公开接口启动实际的 CLI、MCP 客户端和外部工具。正式运行 Rivo 无需 Python。各模块需要的 JDK、样本提交和仓库缓存见[测试策略](../docs/TEST_STRATEGY.md)。

| 目录 | 验证内容 |
|---|---|
| [analysis](analysis) | 上下文、数据流、影响范围、受影响测试和故障定位 |
| [framework](framework) | Spring、Gateway、数据映射与注解处理器 |
| [jvm](jvm) | JDK 8 兼容性、编译器对照和 JFR |
| [projects](projects) | Gradle、Maven 和 IDEA 的工程模型、编译、运行与调试 |
| [protocol](protocol) | 独立 MCP 客户端的协议、传输和调试会话 |
| [refactoring](refactoring) | 按重载改名、修改方法签名、提取变量、提取方法和真实项目回归 |
| [stdio](stdio) | Rust 进程级测试，由 [stdio.rs](stdio.rs) 汇总 |
| [support](support) | 多个领域复用的测试客户端与子进程配置 |
| [inspection_kts.rs](inspection_kts.rs) | 真实 Rust 子进程、PSI、脚本编译与执行、错误报告和取消 |
| [fixtures](fixtures) | 随源码版本化的最小工程与 JVM 源文件 |

`.java` 文件只允许放在 [fixtures](fixtures)。它们是解析、编译、重构和运行测试的输入。[结构测试](architecture.rs)会检测其他目录中的 Java 源文件。验收程序可以直接调用外部 `javac`。

## 快速验证

设置 JAVA_HOME 指向本机的 JDK 8，在 PATH 中加入其 bin 目录。运行完整套件时另按 [Java 8 指南](../docs/guides/java8.md)配置工具 JDK 和 Kotlin。独立 MCP 客户端使用 Python 3.12 和 mcp 1.30.0。下例以 uv 运行客户端，也可先将依赖装进本地虚拟环境。

```sh
cargo test --workspace --locked
cargo build --locked
python3 -m tests.refactoring.method_reference --binary target/debug/rivo
uv run --with mcp==1.30.0 python -m tests.protocol.strict_client target/debug/rivo
```

## 添加场景

Rust 领域用例与实现放在同一 crate 下。跨进程验收按主体选择上表中的目录，用模块名启动，例如 `python3 -m tests.refactoring.extract`。仅查询工程时使用 [read_only](support/cli.py)。涉及开发权限时先将源码复制到临时目录或在其中生成独立工程，验收结束后自动清理。不同测试进程共享样本时不要修改样本。
