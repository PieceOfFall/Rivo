# 从检查扩展到首个分派方法

[逐项表格](inspection-dispatch.tsv)以短名排序。IU-263.8311.190 的 165 份包含这两种声明的 XML 位于 151 个归档中，2,308 个不同实现类分布在 155 个归档中。包含用到的父类共检查了 2,470 个类文件。按同版 REA 清单定位外部类及内部类，核对归档和类摘要，用 IDEA 自带反编译器提取代码。另用 `javap -p -s -c` 按方法名、描述符、非静态、非私有且存在方法体的条件逐个重查声明位置，与类文件方法表得到的定位相同。附表只保留定位信息和摘要。

## 读取表格

* declaration 取归档路径与 XML 条目。implementation 是 XML 声明的完整类名，含内部类的 `$`。declaringClass 是下表所述入口的实际声明者。三者各有独立 SHA-256，均取解压后原始字节。implementationJar、declaringJar 对应各自归档。复核时用类全名把点换成斜线，再加 `.class`。同名简单类不能互相替代。
* shortNameSource 指明 1,734 项显式短名和 574 项由简单名依次剥去 Inspection、InspectionBase 后缀所得的短名。该批短名无冲突。suppressId 记录有 EP 的包装器读到的主 ID，global 记录短名。291 条局部声明设置 suppressId，23 条设置 alternativeId。普通扩展属性 id 有 7 条，未拿它填主 ID。备用值缺失记 `-`。对于全局转局部须再查[共享局部实例](global-local.md)。
* language 用 `*` 表示属性缺失的 6 项，用 `(empty)` 表示空串的 31 项。JAVA 有 943 项，UAST 有 175 项。language 只表示声明，还要经过[方言与元语言判断](local-tools.md)。applyToDialects 缺省 true。level 缺省 WARNING 的有 168 项，显式文本保留原值，注册级别解析失败还需走 [EP 回退](profile-supplier.md)。
* enabledByDefault 缺省 false。2,252 个 local 中 1,602 个显式开启、586 个显式关闭、64 个未设。56 个 global 中 27 个开启、29 个关闭。internal 有 4 个，dynamicGroup 有 2 个，runForWholeFile 有 24 个，unfair 有 18 个，cleanupTool 为真的有 206 个。布尔值按声明及缺省值取 1 和 0，未把检查方案、运行时工具状态或脚本定义写入静态表。

## 定位规则

按类、直接父类到更上层逐级查第一个拥有目标描述符的声明。三参、两参 buildVisitor 的返回值均为 PsiElementVisitor。保留编译器生成的协变返回桥接方法。遇到 LocalInspectionTool 自身的两层默认委托，继续向下查。这里的 method 指到第一个需要单独展开的实现。

| method | 声明条数 | 不同声明方法数 | 调用 |
|---|---:|---:|---|
| visitor3 | 663 | 105 | buildVisitor(ProblemsHolder, boolean, LocalInspectionToolSession)。其余局部项由 LocalInspectionTool 的三参方法转两参。 |
| visitor2 | 1,396 | 573 | buildVisitor(ProblemsHolder, boolean)。其中 642 项落到 com.siyeh.ig.BaseInspection，后者还要调用无参 buildVisitor。 |
| file | 193 | 53 | 两个默认委托最终生成 PsiFileElementVisitor，visitFile 调 checkFile(PsiFile, InspectionManager, boolean)，返回 ProblemDescriptor 数组。 |
| global | 56 | 13 | getSharedLocalInspectionTool() 返回 LocalInspectionTool。44 项是默认 null，[其余 12 项](global-local.md)再按局部工具分派。 |

默认文件访问器提示 PsiFile，null 数组不登记，数组中非空元素逐项 registerProblem，空元素报插件错误。AirWorkflowAgent、CheckXmlFileWithXercesValidator、GroovyAccessibility、GroovyUnusedDeclaration、HtmlNonExistentInternetResource、JavadocHtmlLint、KDocUnresolvedReference、MarkdownNonExistentInternetResource、ShellCheck 的 checkFile 本身落到返回 null 的 LocalInspectionTool。此结论仅限上述方法，仍需核对生命周期钩子、外部高亮或其他入口。

hierarchy 为 ok 表示父类链可追到 InspectionProfileEntry。唯一的 unresolved-parent 为 PyVulnerableApiCodeInspection。在同版归档清单中未定位到 com.jetbrains.python.inspections.PyInspection。子类自身已有 visitor3 实现，可定位到入口，无法据此断言父类或插件实际加载状态。

与 `crates/inspect/src/lib.rs` 核对时，要区分[声明和实例](profile-supplier.md)、[项目动态增删](profile-dynamic.md)、[局部访问](local-visitors.md)和报告输出。这里只核实到入口，检查器内部访问器、间接调用和早退仍要向下追踪。
