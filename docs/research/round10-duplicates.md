# Java 重复片段检查

主录制条件和分母见[六项目复测](round10-six.md)。15bb16a 的 lint_files 对照有 100 条 DuplicatedCode 漏报。独立的两个控制项目使用相同的 IU-263.8311.190、Temurin 21、Java 17，等待 smart mode，调用 direct MCP。第一组 26 个文件、一个重复请求，第二组 19 个文件。每次均取 get_file_problems 和 lint_files。第一组的 36 条 lint_files 提示在修复前全部缺失。[接口回归](../../crates/engine/tests/analysis/java_inspections/duplicates.rs)首轮同文件和跨文件两例均返回空集合。

## 首个分歧

Rivo 先前只有单文件的表达式和声明检查，没有项目级的 Java 片段索引。用 REA 和 JVM 字节码核对本次 IDE 安装中的 DuplicateInspection、DuplicateAnalyzer、JavaDuplicateScope 和下列类。当前检查由 HashFragmentIndex 驱动。旧版 JavaLightDuplicateProfileImplementation 走另一条路径。

* HashIndexFileFilterKt 和 JavaDuplicateScope.acceptsFile 检查项目内容、生成代码、测试源、文件嵌套和大小。该构建 misc/registry.properties 的 duplicates.index.file.maxSize 为 102400，比较为严格小于。全局默认 DEPENDED_MODULES。在索引并合并后，DuplicatesScopeFilter 按同模块、双向依赖关系等限制结果。
* JavaDuplicateScope.findIndexedElements 按类查找方法体，跳过同类名的方法、equals 和 hashCode。Java 的 DuplicateTokenSets 去掉注释、分号、花括号等噪声。圆括号、方括号、点、逗号、加号和赋值等号保留在结构中但不加分。代码块的直接孩子加 3，其余非平凡叶子加 1。DuplicateLanguageState 默认隐藏普通标识符，保留字面量、调用名、点后字段和类型。JavaDuplicateScope 对指定二元运算归一化。
* HashFragmentCollector 后序计算节点摘要，单节点和代码块、连串表达式的子序列分开索引。CommonUtilsKt.weightedWindow 从首个权重达到 15 的区间开始。字节码中 findNext 依次尝试移除左边一项，左右各进一项，或只扩展右边。HashFragmentIndex 排除达到 200 处的键。
* DuplicateAnalyzer 排除本文件内与自身相交的候选。UniteNearbyClonesKt 合并同父节点的重合或邻接窗口，要求另一端也能合并且节点数相同。裁去边缘噪声后重新计分，默认至少 45 分和两处，按主区间去重并滤掉内含片段。最终行数取整个片段，即使编辑器只突出显示第一行。

## 单变量对照

同一串 Math.max 赋值换局部变量名仍报告，换字面量或调用名不报。每句 8 分，5 句不报、6 句报。加赋值每句 6 分，7 句不报、8 句报。给片段中间的一行换行或加入注释，只改变其中一个片段的行数。中途换一个语句可以拆为两个片段。跨文件相同方法、单方法不相交片段、嵌套块、构造器和 hashCode 分别有独立对照。

第二组确认交换加法、乘法操作数和反向比较仍报告，减法、除法、位与和增加圆括号不报告。未限定名称变化可以匹配，this 后的字段名称变化不匹配。单行消息仍用复数 lines。首个方法带 SuppressWarnings 时，第二个方法仍匹配。两个连加表达式只改首尾项时，起点在第二行的首个相同操作数。

## 模块、配置和首轮回放

对四个模块的 17 个 Java 文件录制三套配置，改动仅在检查设置。默认 7 处，同模块及直接依赖可见。切换 EVERYWHERE 并设 minSize=20 后 13 处，增加传递依赖、无关联模块和四行小片段。指定 minimumOccurrences=3 后 3 处，仅三份同样的代码。三者都忽略测试源码和 generated 目录。ModuleManagerBridgeImpl.isModuleDependent 委托 ModuleRootComponentBridge.isDependsOn，后者只查当前模块的 ModuleOrderEntry。公开接口测试保留三个配置和两种依赖方向。

116a094 的五个控制项目按完整 lint_files 诊断匹配分别为 36/36、23/23、7/7、13/13 和 3/3。六项目主请求 get_file_problems 有 101 条重复提示，命中 99 条，没有新增误报。另测的 lint_files 中 Jackson 首次请求在 IDEA 超时，少一条可核对的重复提示。在其余 564 个响应里命中 98/100。只剩 Guava 中的两个 switch。

## switch 的语法边界

首轮的两条漏报涉及 switch 语句。核对 intellij.java.syntax.jar（9cc2d0078c8e）的 StatementParser.parseSwitchLabelStatement 和 intellij.java.psi.impl.jar（894950f4c796）的 PsiCodeBlockImpl。冒号结束一个独立的 SWITCH_LABEL_STATEMENT。后续语句仍是 CODE_BLOCK 的直接孩子，各自有 3 分。箭头规则则包住右边的表达式语句、块或 throw。Tree-sitter 的 switch_block_statement_group 额外包住冒号分支的后续语句。首版按这个分组计算，导致低估。JavaDuplicateScope 不为 switch 语句的代码块建立子序列窗口，表达式另行处理。

独立控制项目取 18 个文件，共 36 个请求。每个冒号分支只返回一个变量时，2 个 case 和 default 不报、3 个 case 开始报。箭头表达式从 5 个 case 开始报。单一冒号分支中重复式赋值从 3 句开始报。另测在 switch 前后各有语句的阈值。

4a21b89 修复前后的独立 switch 对照由 0/18 提升到 18/18，另五组 82 条维持一致。单元工程首次套用默认 Java 8 导致箭头语法被拒，改回实录的 Java 17 后，5 个公共回归测试全部通过。原六项目的 get_file_problems 匹配 101/101 条该检查，逐项目分别为 Jackson 47、Guava 22、Commons 29、MyBatis 1、若依 2 和 PetClinic 0。lint_files 有效对照匹配 100/100，保留一个 IDEA 超时。两种工具均未观察到该检查额外提示。

只覆盖 Java 默认索引设置。现有项目模型能识别测试根与 generated 路径，暂未完整建模 IDEA 的文件嵌套、由外部系统标记的生成文件以及自定义匿名化选项。语法树的分组与 IDEA 还有差别，片段键只在 Rivo 自己的同版本索引中使用。未在其他项目证明零误差。

## 源码附件边界

全工作区的 library_units_equal_a_project_parse_with_usage_data_removed 在 4edf9e0 上失败。项目完整解析会生成 Java 方法体片段，库声明视图和调用方视图都不会生成。Unit.discard_references 将项目视图转换为库声明时也要移除这些项目检查数据，避免将依赖的内部方法体带入项目的重复片段索引。保留原有的逐字节比较，并分别断言两侧的片段为空。

同一轮的 transient_callers_keep_every_fact_except_target_search_positions 显示普通完整解析与调用方解析还多出一项差异。方法体片段只在项目索引构建和预览编辑的 overlay 中使用。增加专用 parse_project 入口，把收集工作移到这个视图。保留一般解析和调用方解析原有的完整比较，另测仅项目入口生成片段并与一般解析对比。源码附件测试从项目入口开始，继续要求移除使用信息后与库解析逐字节相同。
