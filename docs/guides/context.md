# 项目概览与按需上下文

两个工具都可在增强模式和只读权限中运行。不启动构建脚本、JVM 或 Spring 容器。

```sh
rivo --root /path/to/RuoYi --enhanced call understand_project '{}'
rivo --root /path/to/RuoYi --enhanced call get_smart_context \
  '{"symbolFqn":"com.ruoyi.web.controller.system.SysUserController.list(SysUser)","depth":2,"maxChars":4000}'
```

understand_project 汇总工程类型、模块、Java 与 Kotlin 文件、主方法、测试方法、HTTP 入口及组件计数。frameworks 从源码导入路径列出线索，包含样本路径和行号，表示工程引用了相关 API。它不能确定线上实际启用的功能。传入 module 可限定模块。查看完整依赖边可调用 analyze_dependencies。

get_smart_context 接受 symbolFqn 或一组 filePath、line、column。遇到重载请提供签名。返回顺序从目标声明开始，再列出被调用的方法、可能的实现、调用方和测试。depth 取 0 到 4，默认 1。maxSnippets 默认 16，最多 80。多个实现均可能运行时，可结合 find_spring_beans、trace_http_endpoint 和实际调试继续确认。

maxChars 只限制所有 text 字段合计的 Unicode 码点数，默认 12000，最多 128000。元数据另计。片段按原始 UTF-8 文本的半开字节区间 startByte 到 endByte 截取。行号和 UTF-16 列号从 1 开始，结束位置不包含在片段里。truncated 表示候选或文本被截断，单条 clipped 表示该声明只返回了一部分。源码含有的字符串、注释也会随源码片段返回，交给远程客户端前需确认项目共享权限。

## 双向数据流

```sh
rivo --root /path/to/RuoYi --enhanced call trace_data_flow \
  '{"symbolFqn":"com.ruoyi.web.controller.system.SysUserController.list(SysUser)","direction":"forward","parameter":"user"}'
rivo --root /path/to/RuoYi --enhanced call trace_data_flow \
  '{"symbolFqn":"com.ruoyi.web.controller.system.SysUserController.list(SysUser)"}'
```

按声明、形参名或 filePath、line、column 指定起点。默认追踪返回值来源。forward 追踪值的去向。两个方向的 from 和 to 始终沿实际值的流向排列，节点 0 是查询起点。callSite 表示该步绑定的调用位置，conditional 表示条件下可能发生的传递。literal 仅提供源码位置。默认最多 16 步、200 个节点和 32 个文件，可用 depth、maxNodes 和 maxFiles 调整。

结果来自静态源码。局部变量的直接重新赋值会替换前一版本。能证明 setter 将形参赋给当前实例字段时，receiverWrite 表示该参数参与构造后续返回状态。遇到无工程源码的外部调用，opaqueArgument 和 opaqueReceiver 仅表示可能影响结果。当前未完整模拟对象别名、反射、闭包、循环次数、并发访问、控制依赖及库内部行为。检查 opaqueCalls 和 truncated，避免把未到达的节点视为确定没有依赖。
