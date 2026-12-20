# IDEA 非界面工具与共享能力

[固定协议](../../crates/engine/protocol/idea/2026.3.1.json)的 91 个名称中，排除 open_file_in_editor 和 get_all_open_file_paths。下列 89 个工具按主入口归组，每项只列一次。cargo test --test contract 检查清单是否缺失或重复，并独立验证实际注册的协议结构。此表记录调用入口和下游依赖，行为验证状态见[共享语义复核](idea-shared-semantics.md)与[兼容记录](../MCP_COMPATIBILITY.md)。

所有入口先通过 Engine 的授权、参数校验、工程选择和预算。跨工具调用也经过相同检查。入口路径相对于 crates/engine/src/tools。

| Rust 入口 | 共用依赖与复核重点 | 工具 |
|---|---|---|
| [mod.rs](../../crates/engine/src/tools/mod.rs) | 命令分词、路由、参数结构、权限 | `execute_tool` |
| [workspace/files.rs](../../crates/engine/src/tools/workspace/files.rs) | 工程路径、虚拟文件、编码和原子写入 | `apply_patch` `create_new_file` `list_directory_tree` `read_file` |
| [workspace/search.rs](../../crates/engine/src/tools/workspace/search.rs) | 文件索引、过滤、文本匹配、类和成员索引、导航源 | `search_file` `search_regex` `search_symbol` `search_text` |
| [execution/project.rs](../../crates/engine/src/tools/execution/project.rs) | 模块、源码根、构建模型、依赖解析 | `get_project_dependencies` `get_project_modules` |
| [code/navigation.rs](../../crates/engine/src/tools/code/navigation.rs) | 符号选择、方法绑定、引用索引、文档、调用树 | `analyze_calls` `get_symbol_info` |
| [code/inspection.rs](../../crates/engine/src/tools/code/inspection.rs) | 解析与控制流、框架语义、检查配置、抑制和排序 | `get_file_problems` `lint_files` |
| [code/inspection_kts.rs](../../crates/engine/src/tools/code/inspection_kts.rs) | 语法树、脚本子集、检查定义、作用域和执行预算 | `compile_inspection_kts` `generate_inspection_kts_api` `generate_inspection_kts_examples` `generate_psi_tree` `run_inspection_kts` `run_inspection_kts_examples` `run_inspection_kts_project` |
| [code/formatting.rs](../../crates/engine/src/tools/code/formatting.rs) | 语法树、导入作用域、格式设置、写入版本 | `optimize_imports` `reformat_file` |
| [code/refactor.rs](../../crates/engine/src/tools/code/refactor.rs) | 符号绑定、全工程引用、冲突检测、变更事务 | `rename_refactoring` |
| [code/convert.rs](../../crates/engine/src/tools/code/convert.rs) | 类型、空值与 Java 到 Kotlin 的转换规则 | `convert_java_to_kotlin` |
| [workspace/vcs.rs](../../crates/engine/src/tools/workspace/vcs.rs) | 仓库根、工作树状态、路径映射 | `get_repositories` `git_status` |
| [workspace/changelists.rs](../../crates/engine/src/tools/workspace/changelists.rs) | 变更归属、活动列表、持久化 | `create_changelist` `delete_changelist` `get_changelists` `move_changes_to_changelist` `set_active_changelist` |
| [workspace/terminal.rs](../../crates/engine/src/tools/workspace/terminal.rs) | 信任域、进程环境、退出与取消 | `execute_terminal_command` |
| [execution/build.rs](../../crates/engine/src/tools/execution/build.rs) | 构建模型、编译模块、诊断转换 | `build_project` |
| [execution/run.rs](../../crates/engine/src/tools/execution/run.rs) | 运行配置、类路径、测试过滤、进程 | `execute_run_configuration` `get_run_configurations` |
| [execution/coverage.rs](../../crates/engine/src/tools/execution/coverage.rs) | 运行配置、覆盖数据、类到源码行的映射 | `coverage_get_file` `coverage_get_stats` `coverage_get_status` `coverage_run_configuration` |
| [execution/debug/sessions.rs](../../crates/engine/src/tools/execution/debug/sessions.rs) | 会话、进程、线程暂停与恢复 | `jvm_debug_get_thread_dump` `xdebug_attach_to_process` `xdebug_control_session` `xdebug_get_debugger_status` `xdebug_get_process_output` `xdebug_run_to_line` `xdebug_set_breakpoints_muted` `xdebug_start_debugger_session` |
| [execution/debug/breakpoints.rs](../../crates/engine/src/tools/execution/debug/breakpoints.rs) | 源码位置、方法和异常事件、请求生命周期 | `jvm_debug_list_exception_breakpoints` `jvm_debug_list_method_breakpoints` `jvm_debug_set_exception_breakpoint` `jvm_debug_set_method_breakpoint` `xdebug_list_breakpoints` `xdebug_remove_breakpoints` `xdebug_set_breakpoints` |
| [execution/debug/inspect.rs](../../crates/engine/src/tools/execution/debug/inspect.rs) | 栈帧、线程、求值、变量读写与失效 | `xdebug_evaluate_expression` `xdebug_get_frame_values` `xdebug_get_stack` `xdebug_get_threads` `xdebug_get_value_by_path` `xdebug_set_variable` |
| [execution/debug/memory.rs](../../crates/engine/src/tools/execution/debug/memory.rs) | 堆快照、实例和可达性、对象身份 | `jvm_debug_memory_class_snapshot` `jvm_debug_memory_closest_gc_roots` `jvm_debug_memory_get_instances` `jvm_debug_memory_read_fields` |
| [database/connections.rs](../../crates/engine/src/tools/database/connections.rs) | 凭据边界、驱动、连接池、会话 | `create_database_connection` `edit_database_connection` `list_database_connections` `test_database_connection` |
| [database/metadata.rs](../../crates/engine/src/tools/database/metadata.rs) | 连接、对象目录、标识符和分页 | `get_database_object_description` `introspect_schema` `list_database_schemas` `list_schema_object_kinds` `list_schema_objects` `preview_table_data` |
| [database/queries.rs](../../crates/engine/src/tools/database/queries.rs) | 语句、会话、结果游标、取消 | `cancel_sql_query` `execute_cross_db_query` `execute_sql_query` `fetch_query_result` `list_recent_sql_queries` |
| [database/exchange.rs](../../crates/engine/src/tools/database/exchange.rs) | 结果集、格式、文件授权、导入预览 | `export_query_result` `inspect_import_file` `inspect_import_query` `list_data_extractors` |
| [database/import.rs](../../crates/engine/src/tools/database/import.rs) | 预览后的写权限、事务和失败恢复 | `import_data` |
| [integrations/mod.rs](../../crates/engine/src/tools/integrations/mod.rs) | 当前会话、外部浏览器工具、平台能力 | `air_set_session_title` `get_chrome_connect_cli` `prepare_chrome_auto_connect` |
