# 调试 JVM 程序

Rivo 内置 Rust JDWP 客户端。通过长连接 MCP 启动一个受信任的工程，多个请求复用同一个会话。开发权限允许执行项目代码，调试方法调用也可能改变应用状态。使用只读配置的服务不能启动、附加、修改或查看运行中会话。

## 首次调试

准备包含 javac 和 java 的 JDK。编译 Java 时保留局部变量信息。Rivo 的直接 Java 编译默认传 `-g`。先调用 get_run_configurations 确认配置或可运行行。在同一个 MCP 客户端中依次发出以下请求。示例使用 [Trial.java](../../tests/fixtures/jvm/Trial.java)。

| 工具 | 参数 |
|---|---|
| xdebug_set_breakpoints | `{"breakpoints":[{"filePath":"src/demo/Trial.java","line":4,"enabled":true,"condition":"n == 1","temporary":true,"suspendPolicy":"ALL","isLogMessage":false,"isLogStack":false,"isCaptureThreadDump":false}]}` |
| xdebug_start_debugger_session | `{"filePath":"src/demo/Trial.java","line":7}` |
| xdebug_control_session | `{"action":"WAIT_FOR_PAUSE"}` |
| xdebug_get_stack | `{}` |
| xdebug_get_frame_values | `{"frameIndex":0,"depth":0}` |
| xdebug_evaluate_expression | `{"expression":"n * 4"}` |
| xdebug_set_variable | `{"path":["n"],"newValue":"10"}` |
| xdebug_control_session | `{"action":"STEP_OVER"}` |
| xdebug_control_session | `{"action":"RESUME"}` |

修改发生在第二轮循环。单步后 value 为 20，最终输出为 0、20、4、6。用 xdebug_get_process_output 传入启动时返回的 sessionId 读取输出。完整可执行示例见 [外部客户端测试](../../tests/protocol/jvm_client.py)。

* 启动前设置的断点会在类加载时绑定。更新同一断点会替换配置。删除默认按 agent 所有者过滤，旧 IDEA 行断点归 user 所有。各项目的断点独立保存。
* 通过 xdebug_get_debugger_status 查看活动会话和最多五个最近结束的会话。有多个活动会话时传 sessionId。RESUME 的 timeout 为 0 时立即返回，等待暂停可与其他客户端的暂停或停止请求并发。
* 调试值路径从帧中可见的名称开始，后续为字段名或十进制数组下标。例如 `["values","1"]`。增强模式也接受 `[1]` 和 length。显示深度最高 16，展开最多 1024 个节点。
* 暂停或单步后，Java 帧会显示附近的字段、数组元素和长度等表达式。它们可直接作为路径第一段，例如 `["box.count"]` 或 `["values[i + 1]"]`。自动显示最多 32 个表达式，不调用方法，不执行赋值和自增。单项求值出错时其他值仍可查看。源码与会话开始时的版本不一致时跳过自动推断。
* 显式求值支持常用 Java 字面量、算术、逻辑、三元运算、字段、数组、部分方法重载、赋值和前后缀自增自减。修改后的值立即生效。条件及日志表达式不调用目标方法。当前不支持任意代码块、完整 Kotlin 表达式和所有类型转换。
* 手动线程转储和断点转储共享 33 份临时文件。通过 read_file 读取返回的路径。转储在采集后恢复挂起状态，显示平台线程，扩展模式附带线程组。专用虚拟线程和协程提供者尚未接入。

## 线程、递归栈和输出分页

* `xdebug_get_threads` 默认返回 50 条。严格模式最多 200 条，暂停时将当前线程置顶，并在完整列表中保留它。按返回的 `offset` 和 `limit` 翻页，用完整的 `id` 查询栈。增强模式每个线程只出现一次，最多 500 条，也接受当前 JVM 返回的纯数字线程编号。
* `xdebug_get_stack` 默认返回 200 帧，可通过 `limit` 增大。单次最多返回 4,096 帧。根据 `totalFrames` 与实际返回的帧数更新 `offset`。当前方法有递归时，序号从栈底开始计算，连续翻页保留这些序号。相互递归的其他方法按原名显示。
* `xdebug_get_process_output` 的起始行从 0 算起。客户端可以取上次的 `endLine` 作为下次的 `startLine`，刚好到末尾会得到空字符串。超出当前保留范围会报错。进程退出后指定启动时的 `sessionId` 才能继续分页。每页允许 1 至 10,000 行。

## 在暂停点求值

在 [Watch.java](../../tests/fixtures/jvm/Watch.java) 的第 21 行暂停，启动参数为 `Ada Beta`。以下是传给 xdebug_evaluate_expression 的 expression 值。对象编号由 JVM 生成。

| Java 表达式 | 结果 |
|---|---|
| `new Watch.Box().name` | `"Ada"` |
| `new StringBuilder(item).append(9).toString()` | `"Ada9"` |
| `item instanceof CharSequence` | `true` |
| `new int[][]{{2,4},{6}}[0][1]` | `4` |
| `(byte) 255` | `-1` |
| `String.class.getName()` | `"java.lang.String"` |

* 显式调用可在暂停线程中执行构造器和方法。其他线程不会随调用一起恢复，依赖其他线程持有的锁可能导致超时。被调方法抛出的异常作为带类型、消息和编号的错误值返回。调用前发生的修改仍会保留。
* 类型匹配使用虚拟机中的类、接口、数组和原始类型拓宽规则。构造器仅在当前类中查找。找不到唯一的匹配或多个类加载器定义同名类时可能拒绝执行。复杂泛型、自动装箱、可变参数和依赖静态声明类型的重载仍有限制。
* 表达式最多 16 KiB，嵌套深度最多 32。直接创建或克隆的数组在一次表达式中合计最多 65,536 个元素，最多 16 维。该上限无法约束应用方法内部的分配。自动显示不会调用应用的 toString、size 或 getMessage。

## 附加到正在运行的进程

Linux 上的 xdebug_attach_to_process 接受当前用户所属的本机 Java 进程 PID。目标须在项目根内运行，且已经显式配置回环地址和固定端口的 JDWP 监听。Rivo 核对进程工作目录、用户、可执行文件、调试选项及其监听套接字所有权，拒绝远程地址和无关工程。停止附加会话会断开连接并让原进程继续，停止由 Rivo 启动的程序会结束对应进程组。

## 排查对象保留

1. 在目标操作之前暂停，调用 jvm_debug_memory_class_snapshot，保留 snapshotId。第一次只设基线，classes 为空。
2. 运行至下一个断点，再调用同一工具，将前一个 ID 传为 baselineId。可设置 includePackagePrefixes 缩小范围。强制回收会先释放此前固定的对象。
3. 向 jvm_debug_memory_get_instances 传入返回的 typeHandle。使用实例 handle 和字段提示批量调用 jvm_debug_memory_read_fields。groupBy 可以按共同字段分组。
4. 向 jvm_debug_memory_closest_gc_roots 传入少量 objectHandles。每棵树从目标出发，parentId 指向更靠近目标的节点。Rivo 通过 JDK 自带的 JDWP 代理检查活跃栈槽和静态引用。严格模式按协议将后端编码为唯一允许的 memory_agent，增强模式使用具体实现名 jdwp。没有加载 JetBrains 的原生内存代理。深度和节点预算限制了搜索。JNI 及其他虚拟机内部根不能仅凭这些结果排除。

当前接口以 IDEA 2026.3.1 的实机结构为准。原生内存代理的内部根类型及调用栈上的自动表达式推断仍有差异。
