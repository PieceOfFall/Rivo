# 实现参考

* [IDEA 符号搜索和调用分析](IDEA_NAVIGATION.md) 记录 2026.3.1 无头 MCP 的调用路径、原始指令位置与独立样例。可按[复核步骤](navigation/verification.md)用本地发行包重建证据。
* [IDEA 2026.3 官方文档](https://www.jetbrains.com/help/idea/2026.3/mcp-server.html) 标注的工具和参数作为公开接口目标。
* [IntelliJ Community 263.8311.190 的 MCP 实现](https://github.com/JetBrains/intellij-community/tree/idea/263.8311.190/plugins/mcp-server) 用于核对行为。公开源代码包含 Apache-2.0 许可的组件。Rivo 中的 Rust 代码单独编写，没有随项目分发 IDEA。
* [官方 MCP Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) 承载标准输入输出和 Streamable HTTP。传统 SSE 的事件流与 POST 入口在 Rivo 传输包单独实现。
* [Zed 语言服务器](https://zed.dev/docs/extensions/languages) 和 [调试扩展](https://zed.dev/docs/extensions/debugger-extensions) 可通过外部进程复用相同服务。考虑到 MCP 插件分发的弃用计划，MCP 保持独立可启动。
* [Oracle 官方 Rust 驱动](https://github.com/oracle/rust-oracledb) 是候选驱动，需区分 beta、数据库版本及加密方式支持。
