# 贡献指南

参见[架构地图](docs/ARCHITECTURE.md)和[分层检查](tests/architecture.rs)。系统使用 Cargo workspace。新增功能应由一个领域模块拥有，传输层只处理协议。面向多个入口的规则放在领域库内，避免在 CLI、MCP 和编辑器适配器之间复制逻辑。

## 修改工具

1. 在对应 crate 的 tests 目录补充真实输入和期望结果。跨进程用例按[端到端测试目录](tests/README.md)归类，从仓库根目录按模块运行。
2. 在领域包实现能力。将公开参数、权限和调用绑定放到 crates/engine/src/tools 下对应模块。新模块在 tools/mod.rs 登记。未实现的接口不得进入工具列表。
3. 修改公共行为时更新兼容性记录和限制。新增缓存需同时定义失效条件、容量和版本迁移策略。
4. 运行下面的检查并报告平台差异。禁止在用例中写入开发者已有的配置或数据库。

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --locked
uv run --with mcp==1.30.0 python -m tests.protocol.clients target/debug/rivo
```

跨语言的客户端验证只用于测试。Rust 可执行文件本身没有 Python 运行时依赖。

## 提交范围

每个改动聚焦单个用户场景。提交描述应包含使用方法、验证记录和已知限制。构建产物、临时生成文件、凭据、个人路径、下载的第三方工程和测试数据库不能提交。协议和 [Java API 版本数据](crates/java-se/data/README.md) 属于运行时输入，更新时请注明来源、再生成命令和校验依据。性能报告需固定输入版本和硬件，禁止将多次查询的最佳时间当作 P95。

## 本地构建开发包

在受支持平台（Linux x86_64/arm64、macOS arm64/x86_64、Windows x86_64/arm64）的干净提交中执行以下命令。需要 Python 3.9+、Git、Rust stable 和工程所需的系统编译工具。

```sh
python3 tools/package/test_package.py
python3 tools/package/build.py dist
```

Linux x86_64 原入口 `tools/package/linux.py` 与 `tools/package/test_linux.py` 保留兼容；macOS 也可使用 `tools/package/macos.py`。打包过程使用 Cargo.lock 和当前提交中的源文件，检查构建输入有无未提交改动。默认写入 dist，Unix 产出 `.tar.gz`、Windows 产出 `.zip`，包含本机优化版、源码、`build.json` 与校验和。验收脚本在临时目录中连续打包两次，对照归档内容和 SHA-256，再从独立的用户目录进行 CLI 验证。相同输入的归档一致性不保证不同编译器、操作系统和依赖缓存上重新编译的二进制逐字节相同。脚本不执行签名、上传或发布。
