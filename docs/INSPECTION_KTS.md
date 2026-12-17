# 使用 inspection.kts

脚本工具使用现代 JDK 和 Kotlin 2.5.0 独立编译器。使用 RIVO_TOOLS_JAVA_HOME 和 RIVO_KOTLIN_HOME 可直接指定安装目录，验收使用 JDK 21。项目本身可通过 RIVO_JAVA_HOME 选择 JDK 8。普通 Java 查询无需这些脚本组件。

生成 PSI 树只解析传入的文本。Rivo 启动一次性 Rust 子进程，按需加载工具 JDK 的 `libjvm` 和独立 Kotlin 编译器，再通过 JNI 访问 PSI。解析不需要运行 `javac`，也不依赖本地 IDEA 安装。编译工具不会实例化脚本。执行工具会以系统用户身份运行脚本中的所有语句，仅在可信工程使用可信脚本。临时目录用于隔离输入和编译产物，无法阻止脚本访问系统中的其他文件。

```sh
rivo --root . call generate_psi_tree '{"language":"Java","code":"class Meter { int n; }"}'
rivo --root . call generate_inspection_kts_examples '{"language":"Kotlin"}'
rivo --root . call generate_inspection_kts_api '{"language":"Java","wrapInTags":false}'
```

[可运行示例](../crates/inspection-kts/examples) 展示了 Java 方法、Kotlin 函数、注释和跨文件的全局检查。在 MCP 中将脚本内容作为 inspectionKtsCode 字符串传入。run_inspection_kts 需要 contextPath，允许 targetFileContent 覆盖待分析文本而不改动文件。run_inspection_kts_examples 的 examples 每项包含独立 id、projectPath 和 targetFilePath，示例工程位于当前根目录中。run_inspection_kts_project 处理当前项目下允许遍历的 Java、Kotlin 和 KTS 源码。

## 验证正负样例

增强模式下可调用 validate_inspection_kts。传入 inspectionKtsCode 和 pathToSpecification，后者指向工程内的 JSON 文件。下面的规则要求第一份样例第 3 行有命中，第二份样例没有命中。

```json
{
  "examples": [
    {"id":"bad", "projectPath":"examples/bad", "targetFilePath":"Demo.java", "positive":true, "expectedLines":[3]},
    {"id":"ok", "projectPath":"examples/ok", "targetFilePath":"Demo.java", "positive":false}
  ]
}
```

负例的 forbiddenLines 可将不允许命中的范围缩小到指定行。位置使用 1 起算的行号和 UTF-16 列号，结束位置不包含在范围内。此 JSON 约定是 Rivo 的扩展。

## 限制与缓存

一次请求最多 256 个示例、2 万个输入文件和 128 MiB 源码，结果最多 5 万条。编译器和运行进程共享请求限时。每个 Rivo 进程同时处理最多两个脚本或 PSI 请求。编译产物存放在用户缓存 inspection-kts 子目录，按工具 JDK、编译器、脚本接口和脚本内容隔离，单一工具链版本最多持久化 128 组。

执行脚本时只从完成后的独立报告读取检查结果。报告上限为 8 MiB。脚本打印的文本不会进入诊断列表。每个示例有独立的源文件映射，`registerProblem` 要求元素来自当前示例中的输入文件。

脚本接口支持 localInspection、globalInspection、descendantsOfType、parentOfType、registerProblem 和 findPsiFileByRelativeToProjectPath。依赖完整 IDE 索引、特定插件和 Kotlin 分析会话的脚本可能无法编译或解析。参考实例上的编译器缺失限制了对成功返回结构的核对。
