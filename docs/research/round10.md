# 第十轮 Java 工具对照

## 如何读本轮数据

本轮以 `cdd23a2` 为基线。正文和[性能表](../PERFORMANCE.md#第十轮真实工程回放)中的后续短版本号是 Linux 测量时的本地提交。工作区断开后，开发分支根据原补丁和命令记录重新整理了提交，提交号已变化。数值只描述原构建，恢复版尚待重新执行 fmt、Clippy、工作区测试和发布版对照。归档生成和校验见 [Java SE 元数据](../../crates/java-se/data/README.md)。

Jackson 和 Guava 首次录制的 420 项按完整响应计分。基线为 188 项一致，本地 `91bd1a8` 为 266 项一致。分工具统计见[兼容性记录](../MCP_COMPATIBILITY.md#第十轮-java-三项工具)。后续 Javadoc 词法和模块可见性改动只引用各自的定向复测。已用过的清单继续作回归，新的盲测需要另选输入再录制。

## 复核条件

Linux x86_64，IntelliJ IDEA 2026.3.1 完整包 `IU-263.8311.190`，自带 JBR 25，独立配置、插件、用户目录和索引。项目使用 Temurin 21.0.13.1+2，英文消息。等待 MCP 无头服务器完成项目配置和索引，再通过回环地址上的 SSE 执行 direct 调用。Rivo 使用严格模式 stdio。比较时保留整个结构化返回值或文本块和错误标记，数组顺序、列号、签名和 Markdown 都参与比较。仅在单独计算诊断召回率时忽略排列顺序，按带重复次数的完整诊断匹配。

参考包 `idea-2026.3.1.tar.gz` 的 SHA-256 为 `4c7d26bd9241e188f6a419c22d22ce08510fd0a769489573626987bed15ea4f5`。沿用[导航复核](navigation/verification.md)的 REA 7.1.0 归档和成员校验，按类名选取每次检查所需的类及其内部类。使用包内 Fernflower 跟踪调用关系，再用 javap 核对关键比较指令。本文用归档的 SHA-256 前 12 位标识来源。保留测试用例和条件，原始工程、录制、归档和反编译文本只在本地使用。

### 复现盲测

先固定两个未用于上一轮的工程。使用单模块 sample.iml，唯一正式源码根为 `src`，包路径从其下一级开始。库按下表顺序配置模块级 CLASSES 和 SOURCES，二进制与同版本源码包分别放在 `deps` 下。不要把上游仓库的测试或构建产物加入此工程。

| 样本 | 上游提交和源码根 | 语言级别 | 源文件和行数 |
|---|---|---|---|
| [Jackson Databind 3.3.1](https://github.com/FasterXML/jackson-databind/tree/b9f9caa8a70a604667a27472725bf513471400f6/src/main/java) | `b9f9caa8a70a604667a27472725bf513471400f6`，src/main/java | 17 | 578，151,032 |
| [Guava 33.5.0](https://github.com/google/guava/tree/8868c096cfdabbe38170b6e395369c315cfb72a1/guava/src) | `8868c096cfdabbe38170b6e395369c315cfb72a1`，guava/src | 8 | 606，179,408 |

* Jackson 保留模块描述符。按模板 PackageVersion.java.in 生成同目录的 PackageVersion.java，四个替换值为 `tools.jackson.databind.cfg`、`3.3.1`、`tools.jackson.core`、`jackson-databind`。依赖 `tools.jackson.core:jackson-core:3.3.1` 和 `com.fasterxml.jackson.core:jackson-annotations:2.23`。
* Guava 的 module-info.java 用 Java 9 单独验证，未放入 Java 8 源码根。依赖 `com.google.guava:failureaccess:1.0.3`、`com.google.guava:listenablefuture:9999.0-empty-to-avoid-conflict-with-guava`（空包只挂二进制）、`org.jspecify:jspecify:1.0.0`、`com.google.errorprone:error_prone_annotations:2.41.0` 和 `com.google.j2objc:j2objc-annotations:3.1`。

两份源码都已用 JDK 21 的 javac 关闭注解处理后编译。离线[请求生成器](../../benchmarks/strict_inputs.py)只读源码，使用 tree-sitter 0.27.0 和 tree-sitter-java 0.23.5。默认种子 `rivo-v10`。按相对路径加种子的 SHA-256 排序取 120 个文件，跳过包和模块描述符。从同一顺序扫描顶层同名类，完成使方法超过 1,000 个且调用候选超过 500 个的文件后停止。取 15 个类型、按位置排序键抽取 45 个方法，以及当前类中不重载且有方法体的 30 个方法。调用方向交替，深度 1，每页 20 个子节点。先在 IDEA 记录所有结果，再用 Rivo 回放。后续重测属于回归验证。

```sh
python3 benchmarks/strict_inputs.py "$PROJECT" > "$REQUESTS"
sha256sum "$REQUESTS"
python3 benchmarks/strict_replay.py "$PROJECT" "$REQUESTS" --bin target/release/rivo
```

独立重建的两个文件与首次录制输入逐字节相同。Jackson 为 `5cb5e1e668dd0caaf5d03381780d0418ba48ac5bfe48233220e410ae8ccbaff1`，Guava 为 `d9227eed0249011f24bf852d7cc94dc44c6998a4418faabca1acf649d016711a`。性能测试传入 `--compare-bin` 后逐条校验整个 MCP 工具返回值，错误与不完整响应会中止测试。历史版本已知工具错误要按从 1 起的编号逐项显式声明，例如起点版本的 Jackson 第 208 项。

## 未使用成员的搜索成本

* `intellij.java.analysis.impl.jar`（`fd11dec28f82`）中 `UnusedSymbolUtil.processUsages` 对全局作用域查询成员名。若查询代价过大，public 或 protected 成员不再报告未使用。公开属性访问器还可能触发针对属性名的查询，按包含文件的作用域计算。调用者决定是否排除声明文件。另一个入口 `UnusedReturnValueLocalInspection.checkMethod`（`d0b43c839e01`）传入空的忽略文件，并要求引用位于无返回值需求的上下文。
* `intellij.platform.indexing.impl.jar`（`13a0806c2226`）中 `PsiSearchHelperImpl.isCheapEnoughToSearch` 使用 `TextIndexQuery.fromWord`，查询所有上下文，先限定作用域再按虚拟文件计数。匿名处理器 `PsiSearchHelperImpl$2.process` 排除指定文件后累加文件数和文件长度。偏移 73 的 `if_icmpge` 和 84 的 `ifge` 在达到阈值时停止。默认阈值为 10 个文件和 524,288 字节，任一达到即返回 TOO_MANY_OCCURRENCES。
* `JavaFilterLexer.advance`（`decc532f5e71`）也向索引提供注释和字符串中的词。同一文件重复出现的词不增加文件数。语义引用表无法替代这一步。候选文件只影响是否值得进一步分析，不直接证明某个重载被使用。
* 在 IDEA 中给无调用方的公开方法增加 9、10、11 个只在注释里提到它的文件，只有第一种报告未使用。把命中的 4 个文件总长从 524,287 改到 524,288 字节，诊断由有变无。单文件重复 40 次仍然报告。源版本 `cdd23a2` 在 10 个文件时多报一条，比较条件为大于。对应[接口回归](../../crates/engine/tests/analysis/java_inspections/usage_cost.rs)还在同一个进程内改动 Java、文本、XML 和忽略规则。

## 源码 Javadoc

* `JavaDocInfoGenerator`（`decc532f5e71`）先处理注释和标签，再由 `HtmlToMarkdownConverter`（`1c6966fad65d`）通过 HTML 解析器回调生成文档。列表编号在入栈时分别从 0（项目符号）和 1（有序）开始。每层嵌套缩进四格，列表项保证换行，列表结束补段间隔。正文、继承说明和表格单元格都经过这些回调。转义文本和行内代码里的标签不能重新解析成列表。
* `handleStartTag` 和 `handleEndTag` 在 PRE 处只改变保留空白的层数。CODE 在其中生成围栏，在外面生成行内反引号。空白来自文档内容，标签两侧不自行插入空格。原版把 `Code:<pre>x</pre>.` 输出为 `Code: x .`，IDEA 输出为 `Code:x.`。
* `JavaDocUtil` 和 `PsiDocMethodOrFieldRef`（`894950f4c796`）分别处理目标与显示文本。无参数表时依次检查字段、内部类和同名方法。提供参数表时，普通类型按擦除后签名匹配，带参数化类型的引用需更严格地匹配。链接地址取目标声明的拥有类和擦除后的规范参数类型，保留可变参数。显示名由上下文能否解析到同一类决定。见[接口用例](../../crates/engine/tests/analysis/documentation/markup.rs)和[输入](../../tests/fixtures/navigation/javadoc/Series.java)。

## 调用树的限定名与重写

* Jackson 第 208 项的项目类与依赖的同名类都实现了一个接口。IDEA 选中项目方法，原版 Rivo 报出两个候选。检查 `CallHierarchyAnalyzer.resolveTargetPsiElements`（`1c6966fad65d`）可见限定名提供器、完整模式、按最后一个字面点切分的短模式独立运行。短模式的匹配标记为假，仍可能通过名称变体比较进入优先列表。详见[目标合并过程](navigation/call-target.md)。
* `DefaultMethodNavigationContributor.processElementsWithName`（`decc532f5e71`）首先按模式选取方法。其 `hasSuperMethod` 在带点模式且注册项开启时保留重写。普通短模式在索引就绪时，排除有匹配且在搜索范围内父签名的非私有、非静态方法。此处使用层次签名而非方法的注解。首次分歧在 Rivo 补齐声明的阶段，限定查询直接进入窄范围的选择，短模式的竞争者未连接到依赖父类，导致判断为没有父方法。
* 独立对照将同名类分别放入项目和带源码的库，改变哪一侧实现接口，并增加没有声明该方法的中间抽象类。库方法重写时 `local.Twin.status` 只返回本地实现。仅本地重写、双方均不重写、同名静态方法均保留歧义。`Twin.status` 和 `local.Twin#status` 也保留歧义。前者由完整模式命中，后者的短模式仍含所有者。见[公开调用测试](../../crates/engine/tests/analysis/calls/candidates/archives.rs)。

### 词边界与索引键

`TextIndexQuery.getWordEntries` 通过 `StringUtil.getWordsInStringLongestFirst`（`c54bc7c1665f`）按 Java 标识符组成字符切出查询词，每个词按区分大小写的模式生成一个键。默认 `IdIndexEntry.useStrongerHash` 为真，`toFileBasedIndexQueries` 在这个分支只检查 IdIndex。建表时 `IdDataConsumer.addOccurrence` 分别对 UTF-16 原文及逐个 char 转小写的结果做 Java 31 倍累加，散列相同的词指向同一候选文件。查询 `lowercase` 能命中 `LowerCase`，反向查询不一定命中。两个字符的 `Ea` 与 `FB`、`BB` 与 `Aa` 分别共用键，已用只在注释里写前者的 11 个文件确认。

`JavaFilterLexer` 将标识符和字符字面量作为整段加入索引。注释和普通文本经 `IdTableBuilding.scanWords`，把 ASCII 数字、Java 标识符起始字符（去掉美元符号）作为词组成字符，长度超过 100 个 UTF-16 单元的词不加入。普通字符串的转义处理另由 `BaseFilterLexer` 传入开关。独立工程验证了代码中的 `price$usd` 不计入 `usd`，注释中的 `before$token$after` 计入 `token`，字符串内的非 ASCII 前缀不能当作分隔符。`PlainTextIdIndexer` 也走这一分词入口。特殊资源类型插件有独立的词法器，不能从纯文本的验证推及全部文件类型。

## 成员修饰符

对照分别用 JDK 21 的 Java 8、17、21 语言级别。原实现只看显式 final 类和方法的 Override 短名。去掉 Override、增加同名重载、隐藏父类静态方法、遮蔽 java.lang.SafeVarargs 以及引入解析失败的父类，能分离各个分支。

* `ProtectedMemberInFinalClassInspection.checkMember`（`decc532f5e71`）访问每个字段及方法。首先检查类本身 final 且非 protected，再经 `IncompleteModelUtil.isHierarchyResolved` 检查所有可达父类型。非构造方法如有层次签名则跳过。`PsiSuperMethodImplUtil`（`894950f4c796`）合并可继承签名，包括父类同签名静态方法，排除私有方法和接口静态方法。泛型父类按实际类型替换。两个字段共用一个修饰符时，IDEA 的两个接口都保留两个相同位置的结果。
* `PsiModifierListImpl` 给 record 和没有常量专属类体的 enum 隐式 final。后者在 `FinalMethodInFinalClassInspection` 内单独排除。这个检查定位每个显式 final，非静态且有 java.lang.SafeVarargs 时排除。`FinalPrivateMethodInspection` 仅在语言级别低于 9 时应用该注解例外。`FinalStaticMethodInspection` 与前两者独立。后两者还要求 `JavaPsiModifierUtil.isLegalModifierCombination` 成立。独立工程验证同一 private static final 方法同时收到三种提示，分别设置 SuppressWarnings 不互相影响。

## 泛型可变参数

`PossibleHeapPollutionVarargsInspection` 的短名是 `SafeVarargsDetector`，抑制 ID 为 `unchecked`。`HeapPollutionVisitor` 检查 Java 7 及以后最后一个可变参数，排除带标准 SafeVarargs 的方法。根据 `JavaGenericsUtil.isReifiableType` 检查去掉省略号的元素类型，递归处理数组、类型变量、无界通配符及非静态内部类的外部类型。`PsiUtil.isAccessedForReading` 跳过圆括号，只将简单赋值左侧的直接引用视为纯写。独立样本中同名字段、数组元素赋值仍报告，读取参数再重新赋值时不报告。

方法和构造器以名字为位置。record 的规范构造器如果只有隐式声明则定位 record 名，有显式或紧凑构造器则定位构造器名。反向检查 `SafeVarargsOnNonReifiableTypeInspection` 的实际短名含 Non，位置是参数类型。它只在 `GenericsUtil.isSafeVarargsNoOverridingCondition` 成立时检查带注解的可具体化元素类型，private 方法从 Java 9 开始符合该条件。原实现按少数类名识别类型，且在没有修饰符时提前返回。

使用与旧表完全相同的 Temurin 25.0.5.1 和原生成器，先重现原表的 SHA-256。内置表的泛型声明原先只保留 public 方法，导致没有 Override 时找不到 Object.clone 等 protected 签名。增加仅供父签名使用的 P 行，连续两次从 ct.sym 生成同一份文件。逐个 ZIP 条目比对，去掉新增的 2,771 行后全部与原表字节相同。格式和校验值见[元数据](../../crates/java-se/data/README.md)。[接口复测](../../crates/engine/tests/analysis/java_inspections/final_members.rs)包括多层父类、参数化 Map.Entry、同名不同参数及不可解析的父类。

公开测试暴露了更早的分歧。合法的 `(names) = null` 和 `((names)) = null` 被 tree-sitter-java 当作错误，导致整份文件不再执行检查。在已有的二次解析入口中，仅当首次解析有错、左侧子树完整且为可赋值变量时，暂时用等宽空格屏蔽外层括号。只有全文件无语法错误才采纳，源码、换行和位置不变。单测覆盖字段、数组、非 ASCII 名字、字符串和非法左值。三组[公开回归](../../crates/engine/tests/analysis/java_inspections/varargs.rs)已通过。

### 父类文件的依赖范围

第一轮增量逐条比较发现 Jackson 有 6 条原本命中的 protected 诊断丢失。上述 `isHierarchyResolved` 要求可解析完整父类型链。跟踪第一次解析失败的位置可见，一个源文件的父类在另一个源文件中导入的二进制接口没有载入当前检查。显式导入保留了限定名却缺声明，星号导入还缺少库名称供候选选择。独立项目分离子类、父类及只提供字节码的库，用显式导入、星号导入和真正缺失的父类分别验证。检查应在活动模块库内按各层声明自己的导入解析，沿源文件父类型到达二进制边界后再沿用既有的库签名遍历。

### 声明和使用位置的解析范围

* `PsiClassImplUtil.getSuperTypes` 收集 extends 和 implements，必要时补 Object。`IncompleteModelUtil.isHierarchyResolved` 对每一条边执行 `PsiClassType.resolve` 并继续访问已解析的父类。`PsiClassReferenceType.resolveGenerics` 使用该引用的 advancedResolve。`PsiJavaCodeReferenceElementImpl.resolve` 将引用所在文件交给 `ClassResolverProcessor`，由 `PsiScopesUtil.resolveAndWalk` 访问词法声明和 `PsiJavaFileBaseImpl` 的导入。两个可访问的星号导入同名时不能随意选中其中之一。显式导入相对星号导入优先。
* `JavaResolveScopeProvider`（`fd11dec28f82`）按文件所属模块和 TestSourcesFilter 选择 moduleWithDependenciesAndLibrariesScope。`PsiSuperMethodImplUtil.getHierarchicalMethodSignature` 以被检查方法的 resolveScope 为键。`ScopedClassHierarchy` 递归时经 `TypeCorrector`、`PsiSuperMethodUtil.correctClassByScope`（`7c83ea6712c7`）和 isInScope 检查父类。父类能解析自身的非导出依赖时，层次仍完整，但该依赖上的方法在子模块不可见。测试目录的依赖也不能用于补全生产目录父类自身的未解析引用。
* 用独立 IDEA 工程分别验证双星号歧义、显式导入、同包遮蔽、全名、生产与测试目录、无依赖的兄弟模块、导出和未导出库，以及未导出的源模块。第一份 iml 用项目根宏指向模块目录外的 JAR，IDEA 没能解析父类。改用模块相对路径，额外检查每个父文件的诊断，固定可解析与不可解析两类对照。

## Javadoc 标签和外部示例

* `JavaDocParser.parseDataItem` 和 `_JavaDocLexer`（`9cc2d0078c8e`）保留成对花括号和字面量内容。`@snippet` 是专用的 DOC_SNIPPET_TAG。`PsiDocCommentImpl.getDescriptionElements` 在第一个块标签处停止。`PsiDocTagImpl.VALUE_BIT_SET` 包含 DOC_INLINE_TAG，但不含 DOC_SNIPPET_TAG。因此 `JavadocDeclarationInspection.checkInlineTags` 在开头描述中进行 snippet 语言检查，进入块标签的 getDataElements 时不再取得 snippet。代码或字面量里的示例不得重复检查。空行检查也显式排除 PsiSnippetDocTagBody。普通 HTML pre 标签仍允许内部行内标签。
* `JavadocManagerImpl` 登记了标准标签和级别。`checkTagInfo` 区分未知名称和上下文不支持的标签，读取检查配置中的 ADDITIONAL_TAGS。`JavaFeature.JAVADOC_SNIPPETS` 从 18 开始，hidden 块标签从 9 开始。行内的已知标签并不统一调用 isValidInContext。Java 8、17、18、21 分别录制了相同和相邻的正反例。
* `JavaDocReferenceInspection.visitSnippetAttributeValue` 单独访问属性值。`PsiSnippetAttributeValueImpl.SnippetFileReference` 从声明文件的父目录进入 snippet-files。file 使用斜杠，class 使用点并补 java 扩展名。错误定位在整个属性值的起点，含引号时落在开引号。即使语言级别不足，或者位于块标签内，也会检查外部文件。`PsiImplUtil.findDocCommentOwner` 还会核对声明实际拥有的文档，连续两段文档只有后一段属于声明。
* `JavadocDeclarationInspection.checkTagValues` 先在实际声明上执行各 TagInfo 的 isValidInContext。字段、方法、类、模块等各有不同的允许集合。例如 ServiceReferenceTagInfo 仅允许 9 以上模块中的 uses 和 provides，参考名另由引用检查访问。块标签切分在扫描行首时跳过完整的行内标签，避免把示例中的 @return、@param、@throws 和 @see 认作方法文档。已用同一段含 20 处无效上下文的类、字段、构造器和方法文档，以及项目自定义标签配置重新录制。对照两个工程，找回 48 条语言级别和 4 条悬空文档诊断，消除 4 条示例代码中的空行误报。示例内部的 Java 注入检查仍有差异。

回放中 Jackson 同一位置新增 30 个匹配，Guava 新增 1 个。Jackson 另有 6 个已有的误报告警改变了显示签名，位置和数量未变。没有原先匹配而现在丢失的诊断。

## 附加源码的索引成本

`DefaultMethodNavigationContributor` 生成候选后仍须按父方法过滤，最后导航到源文件范围。SDK 搜索重载和同名成员的 [stdio 用例](../../tests/stdio/sdk_calls/parents.rs) 在 debug 下单独运行约 9.46 秒，竞争 CPU 时搜索达到 10 秒并返回部分结果。用相同的 JDK 21、六组类型、全限定调用和两次外部符号查询采样，初始提交 release 版 2241 个 CPU 样本中 63.0% 位于语法解析，20.5% 位于 `uses::record`。源码签名缓存对完整解析的结果无条件执行 `Unit::discard_references`，只有项目引用以及用来展开调用图的源码需要完整的使用记录。等价性边界是整个去引用后的 Unit，含匿名类、参数、局部类型、源位置、访问计数、类型注解、异常、空值推断和语法诊断。

## 未使用声明的签名

`UnusedSymbolLocalInspection.visitMethod` 将 8194（SHOW_TYPE 和 SHOW_FQ_CLASS_NAMES）传给 `HighlightMessageUtil.getSymbolName`。它以 257 显示方法名和参数表。`PsiFormatUtil.formatMethod` 的默认上限为 7 个形参，再多追加 `, ...`。形参之间为逗号空格，类型本身取 `getCanonicalText(false)`，因此类型实参之间不加空格，保留通配符、声明的类型参数、数组和可变参数。这里不能用调用点的实参推断或擦除结果。附加工程以 7 和 8 个参数、遮蔽 java.lang.String 的类型参数、嵌套泛型上下界和私有方法核对 IDEA 的原始标签。

读取附加源码签名时使用同一个语法树和同一个遍历器，省去引用及反射引用记录、简单方法体判定和函数式表达式的使用信息。lambda 参数仍须创建局部声明。对 Temurin 21 的 src.zip、本地用例和两个工程共 17,167 个 UTF-8 源文件（229,918,366 字节），交替执行完整解析后 discard_references 和声明视图解析。逐文件 postcard 序列化对比 0 差异。一次运行分别耗时 47.29 秒和 41.90 秒，计时包含同机其他负载，不作为独立性能基准。420 条工程请求与 232 条合成请求的规范化响应均未改变。

`DefaultMethodNavigationContributor` 在父签名循环中逐一检查作用域和限定名。重复搜索同名方法时，多条层次链会访问相同归档项。仅读取本次查询的同一不可变目录，按归档根和条目名复用父类字节或确认过的缺失结果。上限 512 项、4 MiB。每个候选仍独立扣减遍历字节数并执行桥方法、签名和限定名检查。复测中 652 条规范化响应及额外的 8 次 SDK 搜索完整响应摘要相同，涉及 toString、hashCode、equals 和带类限定的查询。原先受并发负载影响的调试版用例空闲时通过，未放宽超时或部分结果断言。

## 注解、入口点和隐式使用

* `UnusedSymbolUtil.isImplicitUsage` 先查 EntryPointsManager，再遍历扩展。未知注解交给 `SpecialAnnotationsUtilBase.processUnknownAnnotations` 产生快速修复，不自动表示存在引用。Java 8 和 17 的独立工程均验证了普通标记、@SafeVarargs、自定义构造器注解和不能解析的 @external.Inject。后一种情况下 IDEA 仍报告未用类和构造器。
* `LocalRefUseInfo.getGlobalUsageHelper` 使用每个成员的入口点缓存。注册项 java.unused.symbol.strict.entry.points 在本构建默认为 true。类的后代是严格入口时保留外层类，反方向不成立。普通隐式使用没有这个传播效果。`UnusedSymbolLocalInspection.visitParameter` 先按方法的注入状态筛选，再检查形参本身的读写和隐式使用。方法上的生命周期标记和形参上的普通标记不能使所有参数都免检。
* `EntryPointsManagerBase` 的默认集合从 javax.ws.rs.* 和 deadCode 扩展的 getIgnoreAnnotations 取得。项目列表由 JDOMExternalizableStringList 从 EntryPointsManager/list/item 的 itemvalue 读取。`AnnotationUtil.checkAnnotatedUsingPatterns` 先比较限定名或前缀，`MetaAnnotationUtil.isMetaAnnotated` 再遍历注解声明中的具体名称。另建项目实测显式项、通配项、两层元注解、无关的同名注解和只标记一个形参的情况。
* 逐项核对 JavaEE、Spring MVC、JUnit 及 `ImplicitSerializationUsagesProvider`（`8249e2caab16`）的 isImplicitUsage 与 isImplicitWrite。两者检查对象不同，例如 JsonCreator 标记的方法允许隐式调用，只有字段写入提示的注解不等同于方法入口。重复同一成员名的初版探针撞上了全局搜索文件数上限，已改成每个类、字段和方法有唯一名称的对照组。
* `JavaSuppressionUtil.getElementMemberSuppressedIn` 在检查声明和外层容器时识别三种全限定 Generated。自定义同名注解不触发抑制。保留原有增强模式对未知构造器注解的保守行为，严格模式按实录独立断言。

## 搜索导入和文档里的引用

* 在放开普通注解的检查后，先逐条记录新增误报。单独探测的工程含无调用的普通导入、静态单成员导入、按需导入、嵌套类和不同包中的同名成员。IDEA 会保留被导入的类和限定类。按需导入本身不引用单个成员。单成员静态导入命中同名的两个静态重载，同名实例方法仍告警。
* `UnusedSymbolUtil.weAreSureThereAreNoUsages` 对已做本地检查的文件使用 ignoreFile。跨文件经 `JavaFindUsagesHelper` 搜索，方法默认既不搜索所有重载，也不把实现声明本身当作使用。`PsiImportStaticReferenceElementImpl.isReferenceTo` 逐个比较 multiResolve 的结果。`StaticImportResolveProcessor`（`894950f4c796`）只接收静态成员，字段和嵌套类按各自继承关系去掉被遮蔽的候选，方法单独保留。另一个工程验证了通过子类导入父类重载和同名静态方法、字段遮蔽以及同文件导入的区别。
* `UnusedReturnValueLocalInspection.checkMethod` 处理所有使用点。一个独立静态导入即使仅配合丢弃返回值的调用，仍会阻止该警告。对照中同名的普通代码片段不阻止警告。

* `JavaDocParser.parseDataItem` 把 link、linkplain、value、块级 see 交给成员解析，throws、exception、provides、uses 和行内 inheritDoc 使用类型引用。code、literal、普通注释和带引号的 see 不产生同样的引用。跨文件搜到悬空和方法体内的 Javadoc，因此索引范围包含全部 Javadoc 注释。
* `LocalRefUseInfo.Builder` 本地访问 Java 类型引用，普通 Javadoc 成员链接没有对应的 Java 表达式。本地的 #method、#field 不能阻止未用声明告警，而指向另一个类的引用有效。类或方法内部的自身引用会在 registerLocalRef 排除。检查返回值时不忽略当前文件，两次搜索的范围有意不同。
* `PsiDocMethodOrFieldRef` 先找字段，未写参数列表时返回同名方法集合。`isReferenceTo` 检查集合中每个元素。写了参数且使用带类型实参的类时要求签名相等，否则比较擦除签名。重写关系排除父方法。`MethodTextOccurrenceProcessor`（`18255a8218b6`）对唯一解析的实例方法还检查目标是否为它的父签名。相同方法名只出现在实现声明上时不算引用。显示文档时 `JavaDocUtil.findReferencedMember` 省略括号的选择顺序为字段、内部类、首个同名方法，地址用实际声明，显示标签保留用户写的参数形式。

## 覆写、实现和本地引用

* `UnusedSymbolUtil.isMethodUsed` 经 `FindSuperElementsHelper.findSuperElements` 执行 `SuperMethodsSearch.search(method, null, true, false)`。本轮用例中注解存在但签名不一致、无法解析父类、静态隐藏均不能充当覆写。直接父类是项目源码且接口经 Java SE 父类间接引入时，必须从声明处遍历整个层次。匿名类有同样的行为。另有子类直接实现某接口但沿用父类方法的情形。此时 `getSiblingInheritanceInfos` 分别将来自父类和接口的方法替换到子类上下文检查子签名。
* `UnusedSymbolLocalInspection.visitParameter` 对有方法体的实例方法使用 SuperMethodsSearch 和反方向的 OverridingMethodsSearch，二者都没有命中时才检查。抽象声明、静态方法、构造器和接口的 default 方法有不同条件。对照的两个类型层级分别是带类型参数的外部类加无参内部类、带独立类型参数的两层类。省略点号后面的类名将导致继承边丢失。
* `LocalRefUseInfo.Builder.registerLocalRef` 排除声明内部对同一类、同一方法的引用。`isParameterUsedRecursively` 仅当形参的每个引用都是递归调用相同位置的直接实参时排除。另测 private 内部类、接口与普通成员类的位置、消息。
* `PropertyUtilBase.getPropertyName(PsiMember)`（`7c83ea6712c7`）委托简单访问器判断，包含静态访问器。is 前缀默认要求无参且返回 primitive boolean。setter 要求单参数，返回 void 或擦除后为自身类型。属性词只影响搜索成本，不把普通同名词当作使用。

## 注入到 Javadoc 的 Java 示例

* `JavadocInjector.getLanguagesToInject`（`decc532f5e71`）把 snippet 的内容范围作为另一份 PSI 文件处理。未指定语言及大小写不同的 Java 使用 JShell。lang 为 text 或 JavaScript 的内容不走 Java 解析。语言级别低于 18 产生可用性告警，注入仍然有效。
* 同一份声明和示例，只在另一份 Java 文件的普通注释中增删一个同名词。IDEA 实测无外部词时两个重载都报告未用，有词时只有 String 重载报告未用，示例调用参数为整数。`UnusedSymbolUtil.processUsages` 在排除已检查文件后先执行 isCheapEnoughToSearch。ZERO_OCCURRENCES 对没有备选名称的成员直接结束。实际开始搜索时注入文件和忽略的宿主文件是两个对象。跨文件 Java 示例也能独立构成引用。普通注释、字符串和 code 标签仍然无效。
* `PsiReferenceExpressionImpl.isReferenceTo` 比较 advancedResolve 的唯一目标。`JavaMethodsConflictResolver.guardedOverloadResolution` 对唯一候选先返回，然后才对多候选按参数个数和类型消歧。实测唯一声明即使示例漏写实参仍能识别，错误接收者、多个重载和不同语言须另行区分。

## 模块入口与引用

* 将同一组文件分别放入无描述符、具名模块、关闭入口选项的三个 Java 17 工程。取 `Java9ModuleEntryPoint`（`835e8e424fa7`）、`JavaPsiModuleUtil.findDescriptionByModuleInner` 和 `JavaServiceProviderUtil.isServiceProviderMethod` 复核。正式源码和测试各取所属模块对应源码根下唯一的 module-info.java。清单生成的轻量模块不贡献入口。包被 exports 或 exports to 声明时，类自身及其每层外部类需是 public 或 protected。opens 不适用。
* uses 的类型和 provides 的所有实现由描述符上下文解析，公开无参构造器和 public static 无参 provider 也可作入口。其他成员独立检查。只关闭 unused 下的 ADD_EXPORTED_PACKAGES_AND_SERVICES_TO_ENTRIES 时，服务实现仍有普通类型引用，构造器和 provider 重新告警。增量用例连续切换 opens、定向导出、普通导出和空模块，另设测试根的同包导出作为反例。
* `UnusedSymbolUtil.processUsages` 的 TOO_MANY_OCCURRENCES 条件适用于公开、受保护的 PsiMember，包含类。用 11 份只含同名词的外部注释验证了类与其内部方法的不同结果。

## 方法子签名

* `MethodSuperSearcher.processQuery`（JAR `294e6c8bdc84`）沿 HierarchicalMethodSignature 遍历，逐次使用 `MethodSignatureUtil.isSubsignature`。getSuperMethodSignatureSubstitutor 按位置统一方法类型变量，比较替换后的上界集合，排除 java.lang.Object。完整参数相等失败后，仅对没有方法类型变量的子签名尝试把父参数擦除。子类自身的类型变量在这个上下文按自己的最左界擦除。
* `MethodSignatureBase` 把省略号参数按数组比较。`PsiWildcardType.equals` 将无界通配符与上界恰为 Object 的通配符视为相等，不等同 Object。上界和下界方向参与比较，包括经多个父类传递的类型参数。类型使用注解不参与比较，注解参数内出现的逗号等符号也不构成类型的一部分。
* `MethodSignatureBackedByPsiMethod.create` 在 raw 上下文生成擦除签名用于层次表，但 `HierarchicalMethodSignature` 的构造器从原方法重新取参数类型。`PsiSubstitutorImpl.SubstitutionVisitor` 将 raw 的类型变量替换为空，含该变量的通配符也随之变空，与类型变量无关的参数保持不变。实录中 raw 父类的 List<T> 与 List<Object> 不匹配，List<String> 和 List<?> 却可以各自匹配相同写法。切换为带界子类时 plain(Number) 能与 plain(W) 匹配，plain(Object) 不能，W 的上界为 Number。

### JShell 的错误恢复

* 注入逻辑进入盲测后，Guava 一处类和唯一构造器的未用提示同时消失。唯一外部提及位于另一类的 Javadoc 示例，其中类声明的构造器和方法形参不完整。用 15 个类型场景和 34 个语法场景区分，普通的类注释、方法注释、匿名创建、泛型、有效变长形参都有引用，错误位于声明头和方法体时的结果却不同。
* `LowLevelSearchUtil.processInjectedFile` 在注入范围命中时将搜索交给注入文件。`JShellParser`（JAR `9cc2d0078c8e`）按条目尝试导入、声明、语句和表达式。声明和语句要求 hasErrorsAfter 为假，表达式允许恢复。没有任何解析结果时，剩余 token 在意外字符后直接消耗，之前成功的条目仍参与解析。
* `DeclarationParser.parseMethodBody` 委托 `StatementParser.parseCodeBlock`。默认的 parseCodeBlockDeep 为假，使用 parseBlockLazy。类内的错误形参会回滚整个声明，语法错误若仅在方法体里就不会触发这次回滚。对照还覆盖了省略分号、未解析实参、同形字符串及注释。

* 复测时两组 49 个例子的 unused 位置与描述逐项相同。Guava 原始请求 5 的类与构造器告警都恢复，另外两个正向示例仍能阻止方法误报。该文件另外一项空值诊断尚有差异。

### 文档归属、段落与内联引用

* `JavaLexer`、`PrecedingWhitespacesAndCommentsBinder`、`AsteriskStripperLexer`（`9cc2d0078c8e`）处理的是注释 token。传统注释可以隔着空行与普通注释，`/**/` 属于普通注释。只在换行后剥掉连续的行首星号。用字符串反向查找分隔符会把代码示例里的 `/*` 误当成起点。源声明、继承、光标定位、附加源码和 SDK 注释现在复用解析得到的范围。
* `JavaDocInfoGenerator.generateCommonSection` 和 `generateMethodJavaDoc`（`decc532f5e71`）生成各自的表格顺序。版本、弃用、三种 API 说明各取第一项，作者和 since 合并；自定义项逐条输出。`ReturnTagLocator` 优先取第一个块标签，Java 16 起再回退到行内标签。`<pre>` 中的行首 `@Override` 会被当成块标签，`{@code …}` 中的同名内容留在代码里。
* `HtmlToMarkdownConverter`（`1c6966fad65d`）通过 Swing `ParserDelegator` 的开始、结束、简单标签和文本回调生成 Markdown。核对了随构建提供的 JBR 中 `html32.bdtd`，252 个字符实体的名称和值与 W3C HTML 4 一致。原始 HTML、已转义文本与 Java 代码分开处理。嵌套列表有独立的序号，段落和换行取决于当前列表、引用和预格式化状态。处理深度、输出大小与单次请求内读取的类声明均有上限。
* `JavaDocUtil.findReferencedMember`、`getShortestClassName`、`getMemberLabelText` 和 `PsiDocMethodOrFieldRef.findMethods`（`894950f4c796`）分开选择声明和显示名。按名字查找时，字段优先于内部类与方法。显示目标取一个声明，使用搜索保留所有匹配声明。带参数的引用使用直接父类的替换器，形参未带泛型实参时比较擦除签名。用三种继承关系分别引用 String 与 Object，原代码在接口和隔代父类的四个场景各错一条。更新后六个场景与其余使用搜索测试全部通过。`TypeConversionUtil` 只在元素类型擦除发生变化时重建数组，所以 `int...` 和 `T...` 有不同的链接后缀。
* 相同的 jar 与 SDK 入口经 `Catalog.indexed_binary` 找到实际编译产物。按表顺序读取字段、方法、签名、变长标记及常量池，不运行初始化代码。`JavaDocInfoGenerator.generateValueValue` 求引用字段的初始化表达式，自身字段显示值，引用别的字段时生成链接，求不出值保留原始标签。覆盖了直接可变值、依赖变量、转义、字符串拼接、整型运算和常用格式。尚未覆盖所有 Java 常量表达式、完整的 `Formatter` 语法和任意畸形 HTML。
* [文档测试](../../crates/engine/tests/analysis/documentation/markup.rs)和[链接对照](../../crates/engine/tests/analysis/documentation/markup/links.rs)来自单独构造的 IDEA 17 / 21 语言级别工程。首次回放前分组确认公共接口失败，修复后 `cargo test -p rivo-engine --test analysis documentation:: --locked` 通过 39 项，`java_inspections::usage_search::` 通过 22 项。

独立对照的八组 113 次 `get_symbol_info` 请求中，111 次完整一致。两处保留差异分别是块标签中 `</p>` 之后仍有文本时表格单元末尾的换行，以及 `@snippet` 中的符号链接。两个真实工程中相对前一版新增 10 与 7 次完整一致，没有丢掉原先一致的项。这一轮后 Jackson 为 50/60，Guava 为 20/60。

### 继承的内容和父方法列表

* 在 Java 17 工程中分别录制 48 个继承符号、31 个签名替换和分段继承符号，另做接口顺序互换与协变返回类型实验。`JavaDocInfoGenerator.generateMethodJavaDoc` 与 `JavaSuperTypeSearchUtil.automaticSupertypeSearch`（`decc532f5e71`）按描述、参数位置、类型参数位置和返回标签分别寻找来源。先遍历父类，再按声明顺序遍历接口，最后检查 Object。找到但内容为空的参数标签也能终止搜索。嵌套的 `{@inheritDoc}` 从提供标签的声明继续，throws 的描述须在本方法相应标签中显式要求继承。
* `generateSuperMethodsSection` 的依据是 `PsiMethod.findSuperMethods`，与描述的来源无关。按声明类的简单名排序，类实现的抽象方法列在 Specified by，具体方法列在 Overrides。接口的父方法另有筛选。`PsiSuperMethodImplUtil.buildMethodHierarchy`（`894950f4c796`）在声明类内用空替换器作为映射键，把结果传到子类时用实际替换。两种签名的参数擦除不同时会出现两组结果。SDK 与附加源码也先从编译后的签名选定具体重载，再根据描述符读取相应源码，避免只比较参数个数。
* 初次分支合并导致 Guava 中两个原已一致的符号漏掉较早的接口。核对 `putInMap`、`mergeSupers` 和外层 flattened 遍历后，确认先合并得到代表方法，再把不属于该方法声明类继承链的直接父方法传到下一层。令 Later 扩展 Earlier 并重声明相同方法，抽象中间类先实现 Earlier 再实现 Later，子类显示两个方法。交换顺序只显示 Later。将 Later 的返回改成更具体的类型，先声明 Earlier 也只显示子接口。相同规则覆盖存在无关第三方接口、默认方法、经过中间父类的场景。
* `JavaDocInfoHtmlPrinter` 写入表格单元时可能先打开段落。Swing 的段落在单元结束之前也可由段落标签和列表关闭。对比单独的换行、列表后跟文本和显式闭合的段落后，转换器维护每个单元的段落状态。
* [公共接口回归](../../crates/engine/tests/analysis/documentation/inheritance.rs)覆盖描述、标签、可变类型、父类优先级、重载及渲染。初版 7 项和第二轮 1 项在各自的实现修改前都观察到失败，修复后 8 项通过。每次查找限制父类型数量、文档展开体积和二进制读取量。未对所有有编译错误的继承图、冲突默认方法及带多个桥接方法的第三方二进制完成验证。

这一轮修复上述回退后，相对前一轮 Jackson 新增 9 个完全一致的符号，Guava 新增 3 个，两组实录 420 次请求中无一致项退步。Jackson 符号达到 59/60，Guava 达到 23/60。前八组 113 次文档对照达到 112 次完全一致，新增的两组 79 次中 73 次完全一致，6 处仍与修饰符和继承契约等有关。

### 类型参数、声明与缩进

* `JavaDocInfoGenerator.generateClassJavaDoc` 在本类有注释时才生成参数说明。`typeParameterLocator` 按声明位置取名称对应的标签，`findInHierarchy` 只查直接父类和接口。有 `{@inheritDoc}` 时从持有标签的声明再次查找。交换实参顺序、改名、空中间类以及带源码的 AbstractList 和 Map 是独立对照。`generateTypeParameters` 保留显式 Object 上界，仅在有多个形参且每个都显式声明了上界时分行。在所有者链接中这些分隔空白由 HTML 解析合并。
* `PsiFormatUtil.formatModifiers` 的文档选项为 16384。按显式可见性、static、abstract、密封修饰符、final 和字段修饰符依次输出。default、native、synchronized、strictfp 不在这个列表内。`AnnotationDocGenerator.getAnnotationsToShow`（`decc532f5e71`）和 `AnnotationTargetUtil.isTypeAnnotation`（`7c83ea6712c7`）依据解析出的 Documented、Repeatable 和 Target 判断展示位置。方法和 TYPE_USE 均可用的注解出现在类型上。匹配签名时的无注解类型保持独立，展示层从原始声明和 class 文件属性取注解。
* `CodeStyle.getIndentSize`（`46cbaf65ff24`）委托文件设置。`DetectableIndentOptionsProvider`（`8ee1686e0fbe`）先返回当前设置并调度后台检测。对相同文件先请求带界类型再请求方法，以及交换顺序并重复请求，发现首个请求可能用 4，随后稳定为 2。保留首次实录，另存重复请求结果。Rivo 对没有显式项目缩进的文档取检测完成时的值，不模拟后台线程时间。`IndentOptionsDetectorImpl` 仅处理至少 3 行且不超过 1 MiB 的文件。`FormatterBasedLineIndentInfoBuilder` 考察起始于行首的至多 500 个非注释块。`IndentUsageStatisticsImpl` 在缩进减少时退栈，同层复用上一个相对缩进。`IndentOptionsAdjusterImpl` 要求空格行占比和选定缩进的使用占比均严格大于 80%，最大宽度为 8。Rust 用 Java 语法树上的常规声明和语句块区分换行，尚未覆盖 IDEA 格式化器的全部块类型或所有 IDE 设置。
* [声明测试](../../crates/engine/tests/analysis/documentation/declarations.rs)中新增四组公共接口对照，修改之前均观察到失败，修复后文档测试 51 项通过。Jackson 60/60，Guava 39/60。Guava 比前一阶段增加 18 个完全一致项，原来一致的两个方法实录缩进为 4，当前为 2。
* 补做一次独立的 IDEA 会话。原顺序 120 次文件检查后连续重复 3 轮同一批 Guava 符号。第一轮与最初记录逐个相同，第二轮和第三轮完全相同，有四处缩进从 4 变成 2。以最初记录计分仍为 39/60。另对稳定值计分是 42/60，包括上述两个方法。

### 代码片段与类签名

* 在 Java 21 工程对照内嵌、外部文件、外部类、区域、替换、链接、无效路径和非 Java 内容。`PsiSnippetDocTagImpl.getContentRanges`（`894950f4c796`）在去星号之前计算共同缩进，包括内部空行。首行紧接冒号时可以让共同缩进为零。引用搜索中的注入和文档渲染共享取值，保留原文位置。`JavaDocInfoGenerator.generateSnippetValue`（`decc532f5e71`）优先内嵌体，外部属性中 class 先于 file。文件来自宿主旁边的 `snippet-files`，检查和文档共用受工程根及目录限制的解析。
* `SnippetMarkup` 和 `generateSnippetBody` 区分带标记的选区、普通 Java 和其他语言。末尾冒号将操作推迟至本行之后，行内结束标记包括当前行，独立结束标记不产生一行。先选区，再按适用的标记去缩进、替换和生成链接。普通 Java 通过注入上下文或外部文件解析成员，只链接另一个文件里的声明，链接参数取自实际重载。Rust 正则只支持 Java 正则的一部分，限制单个片段的模式数量、展开长度、区域深度和处理量，未覆盖全部无效语法或复杂泛型表达式。
* `PsiClassImplUtil.getExtendsListTypes`、`JavaDocInfoGenerator.generateClassSignature` 和 `JavaDocUtil.getLabelText` 分别决定隐含的父类型、哪些类型要展示、嵌套类的显示名称。对照 record、枚举、注解、显式和推断的 permits 列表，以及内部类的包链接。
* 新增[片段测试](../../crates/engine/tests/analysis/documentation/snippets.rs)与[声明测试](../../crates/engine/tests/analysis/documentation/declarations.rs)，包含模式上限反例。各组先确认失败，修复后 57 项文档测试与 22 项用法测试通过。三个新增对照组的符号请求分别为 27/27、23/23、15/15。真实工程中没有已经完全一致的请求回退，两组完整命中总数不变。Guava 的一处链式调用链接仍不完整。

## 返回值的使用和测试入口

* `UnusedReturnValueLocalInspection.checkMethod`（`d0b43c839e01`）独立调用 `UnusedSymbolUtil.processUsages`，不忽略定义所在的文件。至少有一处用法且每一处都丢弃结果才报告。递归调用本身就是用法，同一方法还可能同时得到未使用方法的提示。未解析到目标的同名表达式不算实际用法。全局查找的公开属性还要检查属性名的搜索成本。使用实际目标的重载、重写签名、导入与文档引用。
* `ExpressionUtils.isVoidContext` 和 `MethodUtils.hasCanIgnoreReturnValueAnnotation`（`fd11dec28f82`）。跳过括号，普通表达式语句丢弃结果，作为 switch 表达式结果的箭头分支保留值。for 的初始化和更新为表达式列表语句，条件要取值。单表达式 Lambda 和方法引用均检查最终目标接口的返回类型。`AnnotationUtil.getSuperAnnotationOwners`（`7c83ea6712c7`）在类型上遍历父类型，`findAnnotationInTree` 继续检查外层声明直到文件。识别 Error Prone 和 AssertJ 的三个完整注解名。对照同名自定义注解、错误接收者、递归、闭包、赋值、重载、静态方法引用和泛型子接口。
* `JUnitUtil.isTestMethodOrConfig`、`JUnitEntryPoint` 和 `PsiClassUtil.isRunnableClass` 分别检查方法、类和可执行条件。JUnit 4 的公开实例方法与 JUnit 5 的非私有实例方法条件不同。后者按照 `org.junit.platform.commons.annotation.Testable` 的元注解链判断，覆盖 TestTemplate 和自定义组合注解。公开的非抽象 suite、setUp、tearDown 还有独立入口规则。TestNG 的 `TestNGEntryPoint` 委托 `TestNGUtil.hasTest`，有直接 Test 注解的方法也可以为 static。`DeprecatedEntryPoint` 依据 `PsiDocCommentOwner.isDeprecated`，包括绑定注释的顶层 deprecated 标签。`UnusedSymbolUtil.isMethodUsed` 对已检查本文件的 private 方法依赖本地用法和隐式使用，所属类仍可因子成员成为入口而被使用。
* [返回值测试](../../crates/engine/tests/analysis/java_inspections/unused_returns.rs)与[入口测试](../../crates/engine/tests/analysis/java_inspections/entry_points.rs)的新增 7 组在修改前分别失败。发现规范化时 `java.lang` 被缩短会影响 Deprecated 等注解的身份后，改用规范类型名。191 项 Java 检查通过。再用真实 JUnit Jupiter 5.12.2、JUnit 4 和 TestNG 的 JAR 对照，发现编译依赖的元注解在读取 class 时已被筛掉。[编译依赖回归](../../crates/engine/tests/analysis/dependency_checks/annotations.rs)先复现，再在注解声明上额外保留元注解的名称，沿现有的模块依赖范围和数量限制展开。注解参数和处理器都不执行。
* 复测 JUnit 4.13.2、JUnit Jupiter 5.12.2、JUnit Platform 1.12.2、TestNG 7.11.0 和 Error Prone 2.41.0。同一组合使用独立编译的 JAR 后原先多报的 14 条未使用提示全部消失。该组 7 个文件的 unused 位置和返回值判断与实录一致。新加的两组共 8 个文件也逐方法核过返回值检查。依赖与本次入口、返回值回归合计 41 项通过。两批真实工程的 420 个请求逐项与修改前相同。仍有限制，包括未穷尽 JUnit 自定义运行器、抽象类的可运行派生类、外部注解与跨模块元注解。

### 将返回值上下文的语法判定移到解析阶段

在 `3561835` 的语义基础上，剖析确认跨文件使用检查仍会为调用方重复生成语法树。复用解析器的祖先栈，将语句与直接 Lambda 体等语法事实按名字偏移存入源文件索引，函数接口和方法引用的目标仍在使用时解析。仅修改被引用接口的返回类型、改变表达式位置和替换源文件的[增量回归](../../crates/engine/tests/analysis/java_inspections/unused_returns.rs)通过。1,786 个共同回放请求的标准化响应相同。

使用 [strict_replay](../../benchmarks/strict_replay.py) 交替执行三个冷、热回合。冷指新进程和空 Rivo 索引，未清空操作系统页缓存。下表为各回合总耗时中位数，单位毫秒。逐请求比较完整 MCP 响应，包括 Commons Lang 中两个实现都应报出的四处重名错误。

| 工程 | 请求数 | 冷，原版 → 优化 | 热，原版 → 优化 | 热，文件检查 P95 | 热，峰值 MiB |
|---|---:|---:|---:|---:|---:|
| Jackson | 210 | 2863 → 2545 | 1944 → 1215 | 52.76 → 29.53 | 88.72 → 89.36 |
| Guava | 210 | 6114 → 5746 | 2250 → 1970 | 33.43 → 29.34 | 146.00 → 145.34 |
| Commons Lang，含补充请求 | 239 | 8657 → 7975 | 3808 → 3328 | 80.16 → 61.44 | 182.45 → 186.52 |

收益集中在文件检查。Guava 热调用层次 P95 从 133.70 到 144.64 毫秒，Commons Lang 的热符号请求合计从 449.39 到 515.24 毫秒，三轮不足以推断这两条路径有改善。

## 泛型工厂方法与接收者

抽取调用链中与业务无关的类型关系，分别构造同名内部类、无继承的工厂、通配符和多个上界的[三个工程](../../tests/fixtures/navigation/call-inference)。先用 javac --release 17 验证，再录制 IDEA。对照实参、显式类型、类型推断、局部变量、返回数组、静态导入和同名方法。原实现能绑定工厂本身，不能继续解析链上的成员。第一组 14 个调用方法只有 3 个能沿反向边找到。第二组 13 个应调用子类方法的调用方找到了 4 个。第三组 8 个应调用父类方法的调用方只找到了 1 个。

* 对应构建的 `MethodCandidateInfo.getSubstitutor` 优先保留限定符的替换，按位置绑定调用点的显式类型参数。缺省才走推断。检查候选的实参与全部上界，不能把显式类型改写成传入参数的具体子类。方法变量可以遮蔽所属类的同名变量。
* `PsiPolyExpressionUtil.isMethodCallPolyExpression` 与 `isInAssignmentOrInvocationContext` 区分有目标类型的调用与直接成为限定符的独立表达式。var 的初始化也是独立表达式。`InferenceSession.checkBoundsConsistency` 先处理相等、下界约束，在没有决定实例的约束时才取上界。检查 `DefaultParameterTypeInferencePolicy` 和交叉类型分支，包含对其他类型变量的依赖。空字面量不能单独确定具体泛型。
* `PsiMethodCallExpressionImpl.captureReturnType` 先替换返回类型，再捕获顶层通配符。`PsiCapturedWildcardType.captureUpperBound` 中限定在 extends 上的约束和声明上界共同作用。super 给出可写入的下界。自引用只在下一次选择成员时继续展开。对照包括通过下界写入子类后仍只能读出父类的例子。

第一轮 5 组接口测试和 363 个相关测试通过。三个微型工程的 79 个调用层次请求全部与 IDEA 相同。Commons Lang 的 asThis 二级树从 47 行恢复到 55 行，5 个重点调用树与实录相同。Guava 有 4 条新增的菱形语法误报，与 1 条新增的正确诊断都涉及形如 Comparator<? super E> 的参数。比较逐条告警时发现了这个问题，完整文件命中数没有变化。

### 重新推断菱形语法

对照 `ExplicitTypeCanBeDiamondInspection.visitNewExpression`、`PsiDiamondTypeUtil.canCollapseToDiamond`、`isInferenceEquivalent` 和 `checkParentApplicability`。先检查语言级别、匿名类、显式注解与推断错误。根据外层表达式能否提供目标类型复制上下文，省略构造的类型实参后重新计算各个类型，比较原参数、推断的通配符方向与适用性。单纯比较实参中的泛型名字既丢弃捕获信息，又无法判断构造器是否实际使用该变量。用[独立工程](../../tests/fixtures/navigation/diamond/Diamond.java)区分依赖参数顺序、无关参数、条件表达式、目标类型、通配符和 SDK 继承。实录为 21 处，第一轮为 23 处，其中误报 7 处，漏报 5 处。

`PsiDiamondTypeImpl.resolveInferredTypes` 还检查单独指定的构造器类型参数、Java 9 以前的匿名类。静态工厂的推断需要保留构造参数在类签名中的位置。首轮在项目类型直接实现 SDK 接口时丢失类型投影，导致数组、集合视图的原有正确提示消失。在[跨 SDK 的反例](../../tests/fixtures/navigation/diamond/Related.java)复现后，让源类型的各层参数化父类型接续 SDK 签名，补充外层参数、super 调用、嵌套构造、匿名类覆盖关系的约束。独立表达式的捕获上界和可写入的下界分开处理。调用链的类型替换有独立的展开上限。

* 公共检查通过。对照两个工具各自的 `Convert2Diamond` 提示，第一组 21 处、第二组在 Java 8 的 14 处和 Java 17 的 15 处的行、列、描述集合完全一致。第二组同一行的内外两层构造提示顺序有差别，完整文件仍有其他待对齐的检查。匿名类有额外非私有方法时，两种级别都不会建议折叠。
* 对照 `d55f6a0` 的两组盲测，Jackson 增加 8 条正确诊断，Guava 增加 20 条。没有新增误报或损失原有匹配。Commons Lang 的重点调用树复测保持一致。Guava 的 Count.equals 调用树分页总数多 1，仍需检查调用方。尚未覆盖任意循环推断变量、多约束最小上界、所有嵌套多态上下文、全部匿名类型的可表示性与空性注解规则。

### 普通实参的泛型父类型

将 Guava 的两个大调用树每页 60 项展开。Count.equals 新增的 `ImmutableRangeSet.Builder.build` 在 IDEA 的 392 个调用方中不存在。定位到 `getOnlyElement(mergedRanges).equals(...)` 的接收者。形式参数为 Iterable<T>，实参为带具体元素的项目列表，沿 AbstractCollection 进入 SDK。未把实参转换到声明所用的父类型就开始绑定，会把 T 当作缺少约束的变量。

同一构建的 `StrictSubtypingConstraint` 先读取实参类并提升通配符边界，再由 `TypeConversionUtil.getClassSubstitutor` 转成目标父类型，逐个产生类型实参的约束。`SubtypingConstraint` 对普通参数产生等式，extends 与 super 产生方向不同的子类型约束。保留 `PsiSubstitutorImpl.substituteWithBoundsPromotion` 中 super 和 extends 的区别。用按不同顺序声明参数的父类、JDK 接口、两层继承、显式父类型、不同重写方法和通配符分别复核。

投影之前还要核对实参的声明类型。一个单独的[导入对照组](../../tests/fixtures/navigation/call-inference/stars)分别用单个、重复、反序与不同持有者的按需导入，另设显式导入优先的对照。旧实现从第二个匹配的按需导入开始就认为简单名有歧义，包括普通和静态导入同一嵌套类的情形。对应构建的 ClassResolverProcessor.dominates 首先比较新旧候选的全限定名，相同时保留已有候选。不同声明仍需比较可访问性和导入优先级，同级冲突保持歧义。

复测中，保留两种导入的 21 条调用请求由 1 条相同升至 21 条。去掉其中一种导入的独立对照从 7 条升至 21 条。另一个导入对照从 5/11 到 11/11。调用与菱形语法相关的 9 个接口测试通过。三组真实工程逐条对比只影响 Guava 的 equals 调用树，移除 1 个多出的工程调用方。将这棵树分页展开后，仍多 212 个 SDK 调用方，少 6 个 SDK 和 26 个工程调用方。

## 调用层次中的依赖声明和导航

用[同一组小工程](../../tests/fixtures/navigation/call-attachments)在 IDEA 中录制有、无源码附件的 40 对查询，再用不同版本的附件录制 30 条。旧实现会在调用方路径展示 class，有时在选择库根后又直接用 Java 源码中的签名替换字节码声明。异版附件包含改过形参类型的重载、只改了泛型实参的同名方法、源码独有的方法及不同的调用关系。另一个对照让工程类通过库中的泛型基类实现库接口，同时引入兄弟实现和同名无关类。

* 反查同一构建的 ClsClassImpl.getSourceMirrorClass 和 ClsMethodImpl.getSourceMirrorMethod。先确定源码所属的顶层类及嵌套类，在同名方法中取首个参数擦除一致的声明。CallHierarchyAnalyzer 取文件时调用 getNavigationElement。无匹配时仍指向二进制。选择根、签名与调用绑定继续用编译产物。
* CallerMethodsTreeStructure 对所选方法及 findDeepestSuperMethods 返回的目标分别做 MethodReferencesSearch。JavaCallReferenceProcessor 排除在派生类中的 super 委托，按原始类、接收者类型及继承到的同签名方法过滤兄弟实现。依赖源码的引用可成为调用方，包括来自没有对应编译方法的函数体。
* CalleeMethodsTreeStructure 将当前声明体的调用与重写项合并。库中的已编译根可展示源码路径，但附件的方法体不会成为该根的直接出边。反向查询和正向查询不能简单地取同一张图的逆。

另核对 PsiScopesUtil.processTypeDeclarations、ClsClassImpl.processDeclarations 与 getInnerClasses。限定符绑定到外部类时，其成员查找包括具名嵌套类。Rivo 已能沿工程源码的成员符号解析，但二进制嵌套类各在单独的文件里。只沿所属类的 InnerClasses 表加载匹配的成员，继续保留变量和字段的作用域优先级。

把同一个调用表达式放到附件内另一个文件又得到 37 条对照。JavaFileManagerImpl.doFindClasses 调用 JavaFullClassNameIndex.getClasses，在 JavaSourceFilterScope 中查询。默认包含类文件和工程源码，只有显式允许或强制搜索时才包含库源码。LibSrcExcludingScope 用于 findModules。PsiJavaFileBaseImpl.processDeclarations 在按需导入前处理当前文件的显式声明，findEnumeratedDeclarations 包括 getClasses。这解释了异版附件的差异。若当前源文件声明了 long 重载，文件中的整数实参选 long。另一文件中的相同调用查到已编译的 int。同理，附件中新出现的函数可以作为调用方，其方法体在同一文件内可继续被引用，但不能补入其他文件见到的 API。新增的二级接口用例初始仅返回工程的 3 行，实录有 5 行。普通类还要经 CallerMethodsTreeStructure.areClassesRelated 检查限定符类，类型参数另有沿上界递归的分支。

复测 4 组调用，40 + 40 + 30 + 37 条响应均与 IDEA 相同，包括两版源码中 8 条选择不存在的编译方法时的错误响应。5 个新增接口测试通过，121 个调用相关测试串行通过。Jackson 的 30 个调用请求从 27 条相同升至 30 条，分页展开 getIntValue 从 1 个调用方恢复到工程内 26 个、依赖中 8 个。该轮未改变 Guava 或 Commons Lang 的盲测响应。源码查询按请求限 4096 个文件、48 MiB 原文，按方法名初筛后最多解析 12 MiB 和 65536 个符号。单次查找的声明层和父类数量另有限额。此轮未验证所有构建工具的附件关联和异版多模块的搜索范围。

## 限定的 super 和类型变量限定符

先在接口、父类、子类和同级类构成的声明树上检查反向调用，发现写成接口名.super.probe() 的委托被算进子类。对照三种父声明同时具有同名方法的工程，包含普通方法调用、方法引用和非静态嵌套类。语法树对方法调用把限定名放进 object 字段，super 是单独的子节点。方法引用把这两部分放在同一个 scoped_type_identifier 中。

同一构建的 PsiSuperExpressionImpl.getType / getSuperType 优先匹配当前类型的直接父接口，保留替换后的参数。以外围类为限定符时，改取该类的直接父类。JavaCallReferenceProcessor 检查 super 指向的类，如果原始类继承自此类，则丢弃该候选。直接对父方法作查询时这条委托仍是引用。

进一步的 25 个请求覆盖三条独立继承路径。Child.msg 的树中，调用父类 Router.msg 的同一个表达式出现 3 次，查 Router.msg 自身时出现 4 次。MethodUsagesSearcher 和 MethodTextOccurrenceProcessor.processInexactReference 在严格搜索中除了直接引用，还接受经 getClassSubstitutor 代入后满足 isSubsignature 的方法。每个最深父声明的搜索独立。CallerMethodsTreeStructure 先检查限定符类和原始类在任一方向的继承关系，类型参数还会递归查父类型。然后 JavaCallReferenceProcessor 对通过父声明搜索的候选再检查限定符能否接收原始类型，不能时核对相同签名的方法是否在搜索集合中。缺少显式限定符时按已解析方法的声明类检查相关性。仅用父声明个数乘直接命中数，无法表示从中间重写方法进来的引用。

增加带有独立的 T 和 U 类、同名方法变量、关联上界、泛型字段、方法引用、交叉上界和通配符的 34 条请求。原实现会绕过变量声明，直接把参数的简单名当作同包类。PsiScopesUtil.processTypeDeclarations 会处理交叉类型的各个分量。捕获类型经 convertToTypeParameter 取上界，数组单独处理。普通类型变量的 PsiTypeParameterImpl.processDeclarations 委托 PsiClassImplUtil 处理。getSupersInner 在没有 extends 时使用 Object，有显式约束时使用对应的上界。变量本身仍是独立的声明，不能提前抹去。还要核对 CallerMethodsTreeStructure.areClassesRelated 对类型参数按所有父类递归、对普通接收者按双向继承关系判断的区别。

单独复核了带上界的通配符。Box 的类变量限定为 Top，实参为 ? extends Sub，Sub 继承 Top 并重写 work。第一版错误地将两者当作互不相关的同级约束，造成选择歧义。PsiIntersectionType.flatten 在合并上界时比较可赋值性并去掉被其他类型涵盖的上界。保留无继承关系的其他约束。补上此步后相关调用与菱形语法的 22 条接口用例通过。

## Object 成员及限定符的参数化类型

另录制一组同时有普通类、接口、数组、类型变量、List 与 Map 结果的调用。AaaOther(Stranger) 调用 equals 时，正向树需要显示 Object.equals，反向查另一个类的 equals 时则应因限定符无关而排除。在相同表达式中换成 T extends Stranger、无界变量或捕获类型，结果会变化。PsiUtil.resolveClassInClassTypeOnly 只为 PsiClassType 取得类。CallerMethodsTreeStructure 在得不到时用方法声明类。PsiScopesUtil.processTypeDeclarations 对数组通过 PsiElementFactoryImpl.createArrayClass 生成仅声明 length 和 clone 的类，因此继承 Object 的公共方法。PsiClassImplUtil.resolveClassReferenceList 在处理接口父类时还包括 Object。两个方向都需要在查找到接收者后加载正确的父声明，且不能把数组的 clone 绑定到受保护的 Object.clone。

又在同一 JDK 21 下更换 11 种声明方式，第一次查询在相同进程中额外复查两次。对继承 AbstractSet<String> 的具体类，Set<String> 类型上的 size 调用被计入，Set<Integer> 与 Set<?> 上的调用未计入。对继承 AbstractSet<X> 的泛型类，三者都计入。对两种类，Collection<Integer> 上的调用均计入。逐步追到以下处理。

* CallerMethodsTreeStructure 由 PsiElementFactoryImpl.createType(PsiClass) 为原始类创建 raw substitutor，父声明的参数来自该类型的继承投影。
* PsiReferenceExpressionImpl.TypeEvaluator 经 PsiImplUtil.normalizeWildcardTypeByPosition 对读取位置的类类型作顶层通配符捕获。PsiMethodCallExpressionImpl 对返回类型同样作捕获。
* TypeConversionUtil.isClassAssignable、typeParametersAgree 和 typesAgree 将原始类型代入限定符所用的父类。允许非检查转换时接受原始类型。对已经捕获的限定符参数要求同一类型。JavaCallReferenceProcessor 在不能赋值时保留限定符上解析到搜索集合内方法的那部分引用，因而直接声明根方法的 Collection 与中间重写的 Set 不同。

[自定义接口](../../tests/fixtures/navigation/call-receivers/Calls.java)包含两级重写、固定参数与保留类型变量的实现、原始类型、显式上界、方法引用和集合返回的捕获类型。最初 7 棵树中 3 棵多出调用方，修复后 7/7 相同。只改变变量身份的中间版本使原有 Classes 样本的两组合法重写多出 4 条未使用提示。复查 MethodSignatureUtil.isSubsignature 及 TypeConversionUtil.erasure、typeParameterErasure，严格签名不等且子方法无类型参数时，应对代入的父方法形参按左侧第一个上界求擦除，才与子方法原形参比较。声明身份的相等性检查应在该步骤之后。对应的既有接口测试 raw_parent_substitution_preserves_fixed_arguments_and_uses_the_childs_erasure 可独立重现。

修正后重跑使用情况、文档继承和调用限定符的 38 项测试，全部通过。相对修改前，同一批合成工程未新增检查误报或丢失命中。限定 super 的 25 条从 14 条相同到 25 条，变量上界的 34 条从 6 条相同到 34 条，混合接收者的 56 条有效调用请求从 27 条相同到 54 条，另有 7 条不存在的查询两端都返回相同错误。剩下的两棵树展开后，工程调用方已一致，SDK 的 equals 调用方仍多 212、少 6，具体 Set 子类的 size 仍多 97、少 13。Guava 的 Count.equals 恢复了 25 个工程调用方，现有 40/41，SDK 行差异与合成 equals 相同。Commons Lang 两棵 hashCode 树的工程调用方从 11/12 和 8/9 到 12/12 和 9/9，两树的 SDK 部分均多 72、少 9。检查和符号信息在这三组真实工程上无变化。

## 声明文件中的嵌套父类

Guava 中一个受查方法通过工程类型调用了其 SDK 父类的 getValue。声明是 AbstractMap.SimpleImmutableEntry，SDK 源文件却是 AbstractMap.java。将这条继承链缩成[独立工程](../../tests/fixtures/navigation/call-receivers/Store.java)，含相邻的 SimpleEntry、同一个接口方法、显式 super、未限定调用、工厂返回的工程类型与本地变量等 16 种调用形式。之前对齐了 6 条。直接 SDK 接收者和显式 super 能查到声明，工程子类的父类查找在到达源码文件前就停止了。

同一构建下，PsiScopesUtil.resolveAndWalk 对无显式限定符的引用执行 treeWalkUp，带限定符的表达式按其类型处理声明。PsiClassImplUtil.processSuperTypes 经 ScopedClassHierarchy.calcImmediateSupersWithCapturing 解析泛型父类型并检查搜索范围。JavaFileManagerImpl.doFindClasses 用 JavaFullClassNameIndex 查类，然后才取该类所在文件。JavaPsiFacadeImpl.findClassesInDumbMode 亦会按所在类的 getInnerClasses 处理嵌套声明。Rivo 的调用根已能定位嵌套声明的外层文件，但父类搜索仅检查了归档的顶层索引。需要沿实际声明类型向上遍历，按该类型所处文件的导入环境扩展，并复用同一嵌套类定位逻辑。文件存在只用于加载候选，最终能否调用仍由签名和继承关系决定。

复测时 16/16 条结果与 IDEA 一致，包含未限定调用、经两层声明的继承和 hashCode 覆盖 Object 的场景。Guava 的 HashBiMap.remove 恢复 SimpleImmutableEntry.getValue 边，盲测调用从 26/30 到 27/30。展开 Count.equals 的所有页还恢复了 TreeRangeMap.coalesce 一项，41 个工程调用方及其使用次数均一致。另两组工程与检查项未变化。

## 匿名类构造、初始化与回调

Guava 的 size 反向树中，两条多出的工程路径都来自创建匿名子类时的构造实参。用[实例调用](../../tests/fixtures/navigation/call-receivers/Holder.java)和[嵌套创建](../../tests/fixtures/navigation/call-receivers/Wrapper.java)分别录制 25 与 14 条请求。匿名类的基类构造引用、实参中的调用、实参中的方法引用及匿名初始化块调用不产生反向树节点。普通创建的构造、外部同一行随后的调用、有名字的字段和方法均有节点。另查正向树，同一匿名类的字段初始化、初始化块和方法体各调用一次，IDEA 返回 3 次，原实现仅 2 次。

在同一构建中，PsiNewExpressionImpl.getArgumentList 对匿名创建取 PsiAnonymousClassImpl.getArgumentList，基类引用也是该匿名类的子项。CallHierarchyNodeDescriptor.getEnclosingElement 找到最近的方法、字段、类或记录组件。CallHierarchyAnalyzer.createCallNode 经 canonicalNamedElement 保留类，isPresentableCallNode 过滤没有名字的声明。这里可见的归属和 Java 在构造实参中求值时的词法作用域应分别处理。CalleeMethodsTreeStructure.collectCallees 则递归访问方法体下的子元素，包含匿名类的初始化块。约束仅用于严格调用树呈现，保留原绑定和普通引用搜索。

两个公共接口测试均在修改前失败。复测 39 条请求中的 34 条成功树、5 条查询错误全部一致。引擎的 130 个调用相关测试均通过。

## SDK 的调用限定符

把[相同的声明树](../../tests/fixtures/navigation/call-sdk-views)放入带源码的库和测试用 SDK。IDEA 录制 7 棵树，包括 4 个工程重写方法。普通依赖视图已相同。测试 SDK 中，工程没有调用任何父方法时，候选初始化只查 Java SE 签名表，未覆盖发行版额外的父类。保留该类并沿编译范围找到 SDK 声明后 Fixed 仍多 5 个调用方、少 3 个。缺的包括继承父类方法后在兄弟类中未加限定符的引用，和声明在上级接口、使用下级接口类型的调用。多的是类型变量、不同实参或通配符捕获下的中间重写引用。

对照 CallerMethodsTreeStructure、MethodTextOccurrenceProcessor 和 JavaCallReferenceProcessor 的同一条处理链。编译调用指令中的 owner 可能是未声明此方法的子类型，也可能只有擦除后的公共声明。使用 javap 对照本轮 JDK 里变量 Class<?>、显式 this 和 Object 形参上的调用，三者的常量池目标均可为 Object.equals。前两者上的引用不出现在无关工程类的 equals 树中。反向搜索需要同时区分经继承实际选中的声明、表达式本身的限定类型和原始类在该类型上的投影。SDK 源码视图不能缓存上一个工程的类型实参或调用树。

[另一组声明](../../tests/fixtures/navigation/call-sdk-selection)让抽象类与接口同时声明同签名方法，再把抽象类放到更深一层。先在普通库中录制，工程实现反向树的 plain 和 same 各一次，explicit 不出现。作为 SDK 时原来缺这两项。另设 Dual 同时继承 Origin 和 Deep，Deep 经 Mid 细化 Origin 的方法，查看 Mid 时 dual 调用计两次。普通库里原来只计一次。JavaMethodsConflictResolver.checkSameSignatures 通过 filterSupers 取层次签名、剔除被重写声明，并对接口和 Object 的重复候选单独处理。类方法继承见 JLS 8.4.8，接口继承见 JLS 9.4.1。按继承边数少的声明优先，会同时选错这两个方向。JDK 21 中 AbstractImmutableList 的六个 size 引用也经两层抽象类继承 AbstractCollection 的声明，直接接口 List 另有同签名方法。

把两个父接口顺序互换后再次对照。调用表达式的解析总是 Mid，任一顺序的调用都能在 Mid 的反向搜索中计两次。但查看参数化工程实现时，Dual<Integer> 的调用出现在实现 Dual<String> 的树中，反序的 Reverse<Integer> 不出现在实现 Reverse<String> 的树中。两种 String 实参均能匹配各自实现。复核 JavaCallReferenceProcessor.process 中限定符不能接收原始类的分支，除了解析结果，还要按搜索根调用 findMethodBySignature。PsiClassImplUtil 在代入父类实参后比较签名，遇到第一个相等的声明就停止。MemberCache 用 JBTreeTraverser.unique().withRoot() 按 getSupers 的顺序访问，FilteredTraverserBase.Meta 默认 PRE_ORDER_DFS。不同顺序下第一个相等签名分别属于搜索根 Origin 与中间声明 Mid。原先仅修正实际方法解析便造成前一组漏算。保留两种顺序的正向和反向断言。

两种顺序的 21 条请求、同一声明放在工程或库里的 16 和 10 条请求，连同既有的两组泛型、限定 super、变量上界样例，合计 120 条全部相同。SDK 的四个分派测试及引擎九个接收者测试也通过。

## 未显式声明父类的重写

新建没有本地调用的工程，按相同的 JDK 21 录制十组请求。Bare.equals(Object) 仍有 351 个 SDK 调用方，hashCode 有 128 个，toString 有 630 个。只改变参数类型或个数的重载均无调用方。通过子类、接口重声明和实现该接口的类查询 equals(Object) 也有 351 个 SDK 调用方。在带源码的库中加入[混合限定类型](../../tests/fixtures/navigation/call-sdk-object)重新录制 9 条。形参 Object、类字面量、getClass、裸调用、显式 this、类型变量、方法引用与返回 Object 和 Class 的调用混用。隔离 SDK 的公开测试中，最初全部缺失。

MethodDeepestSuperSearcher.findDeepestSuperOrSelfSignature 递归访问 findSuperMethods。PsiSuperMethodImplUtil.solveMergeSuperType 对 java.lang.Object 的方法同样处理层次签名。PsiClassImplUtil.getSupersInner 和 resolveClassReferenceList 会将 Object 放入接口的上级列表。IDEA 的 SDK 查询并不要求已有一条工程引用。须按当前可见 SDK 加载可能匹配的声明，再按签名查重写关系；接口的普通成员访问仍须区分 Object 的公共与受保护方法。

加载父声明后，隔离测试从未找到调用方变成在 aaaBoth 里把三处全算进去。javap 验证它们均引用 Object.equals。PsiClassObjectAccessExpressionImpl.getType 委托 PsiImplUtil，类字面量的类型是 Class。PsiMethodCallExpressionImpl 经 PsiTypesUtil.patchMethodGetClassReturnType 处理 Object 的 getClass，带限定符时取限定类型的擦除，裸调用取词法类，返回值的类同为 Class。这里比较的目标是 Object 层次中的重写，必须区分 Class 和 Object。还用普通方法分别返回两种类型，不依赖调用表达式的名字。单文件缺少外部字段或调用返回类型时，需要按引用链补充 SDK 声明。

隔离 SDK 的 5 个 stdio 测试通过。检查使用 Java 17 的工程与 JDK 21 组合时，按工程版本选父声明会跳过 SequencedCollection；到达已选入的 List 也会提前终止。应以实际 SDK 版本求 SDK 声明间的路径，路径的已访问集合与所需文件集合独立。修正后 List<String> 和 Collection<Integer> 上的调用保留，List<?> 和 AbstractList<?> 上的调用排除。工程中的签名选择仍由工程上下文决定。

同一 Linux 实测的中间复测结果如下。表中只计完整翻页的调用方路径，多和少各自计算。匿名同名路径的使用次数仍需另验。

| 目标 | IDEA | 开始处理 SDK 前多 / 少 | 本次多 / 少 |
| --- | ---: | ---: | ---: |
| Guava Count.equals | 392 | 212 / 6 | 7 / 2 |
| Guava EmptyContiguousSet.size | 371 | 2 / 28 | 0 / 0 |
| Commons Lang Fraction.hashCode | 140 | 72 / 9 | 4 / 2 |
| Commons Lang ConstantInitializer.hashCode | 137 | 72 / 9 | 4 / 2 |
| 合成 AbstractSet<String> 子类的 size | 123 | 97 / 13 | 9 / 0 |

空工程的同名重载均不触发 SDK 调用树，但正常重写仍有上述 SDK 数量差异。另有附加源码的普通依赖未搜索到 SDK 的重写调用方。限定符冷查询还要解析较多 SDK 文件。对合成工程的两棵分页树采集 3430 个 CPU 样本，71.3% 经过语法单元提取，其中 33.1% 经过底层语法树构造。此项要单独验证性能与输出等价性。

## 跨文件与库的调用路径

Guava 的 371 个 size 调用方全都存在，有一行计数为 1，IDEA 为 3。工程里的匿名类贡献一次，SDK 里同样显示为 anonymous AbstractSet.size() 的两项在去重时被跳过。录制[混合工程](../../tests/fixtures/navigation/call-attachments/local/Collisions.java)和[库](../../tests/fixtures/navigation/call-attachments/collide)。Worker.read 的本地类、Inspector.read 的匿名类、参数简单名相同而完整类型不同的同一类重载都应分别合并。同名但完整签名中的声明类不同，保持两项。9 条查询原来只对上 1 条，公共测试中根加子节点 10 行，应为 7 行。

CallHierarchyAnalyzer.hierarchyChildren 先用实际描述符创建调用节点，CallHierarchyAnalysisSupportKt.addUsage 以 node.symbol.signature 为键，在 LinkedHashMap 保留首个节点并累加次数。readableSignature 使用 parentQualifiedName 与显示参数。只对语义解析后的节点应用该规则。同一真实声明从编译视图与导航视图同时取得时只算一次。第一次录制中，展开 Worker.read 进入 other；原样再建工程录制进入 inner。CallerMethodsTreeStructure 的成员表是 HashMap，values() 的顺序没有稳定保证。因此分别检查路径、次数和可展开的真实节点，Rivo 采用稳定的声明顺序，不按实录任意选择其中一个。

CalleeMethodsTreeStructure.collectCallees 对主体所有子节点递归，再收集调用表达式、创建和方法引用。具名局部类声明下的调用也在遍历内。原来把局部类构造器放到词法外层方法的路径，并遗漏局部方法中对依赖方法的调用，正向树 3 行，应为 4 行。

另用[嵌套与重载](../../tests/fixtures/navigation/call-local-classes/Upper.java)验证父节点规则。JavaQualifiedNameProvider 对局部声明取不到全限定类名。CallHierarchyAnalyzer.parentQualifiedName 从最近的有名字元素取 qualifiedName，后者可回退到 LONG_NAME。若结果不以点加当前名字结尾，就追加点和名字，最后 readableSignature 补上当前节点的参数。这解释了局部类的显式和隐式构造器为什么都重复类名，也解释了类初始化块的 enter(int, String).First、First.Second 以及成员的 Second.read()。修正前两个不同父方法的 Part 被合并，9 行，应为 10 行。

首次修正后上面 135 个调用测试通过，完整回放仍有两处差异。路径正确，但显示名仍为 enter(int, String).First，使其排在 Second 后面。sortedForRendering 的 compareBy 字节码先比较 getDisplayName()，thenBy 再比较 getSignature()。父方法的参数属于路径，显示名仅为 First。增加严格的显示名称和顺序断言。

复测 19 个局部、匿名和库测试通过，局部类 9/9、嵌套和重载 5/5、其他签名顺序 21/21、第二次跨库工程 15/15 完全相同。第一次录制仍有上述两个下钻请求因展开根不同而不一致，第一层路径和次数相同。

异常分支另录[16 条](../../tests/fixtures/navigation/call-patterns/attempts)，原先 10 条一致。即使 try 和 catch 都 return，后续仍绑定字段。单独 try-return-finally 正常清理，后续绑定模式变量。对应的字节码有如下组合。

1. PsiIfStatementImpl 构建的控制流片段为当前 if。LocalsControlFlowPolicy.checkCodeFragment 对 catch 形参通过 ControlFlowUtil.findCodeFragment 找到的是方法体等外层代码片段。两者不同，isParameterAccepted 返回 false。
2. ControlFlowAnalyzer.visitTryStatement 在 catch 块之前仅在接受形参时写入该变量。generateUncheckedExceptionJumps、generateThrow 和 addThrowInstructions 对处理块首指令使用相对偏移 −1，修补地址时执行加法。因此这里跳到前一条通往正常出口或 finally 的跳转。在有效的可达 catch 输入中，该路径即使在 catch 块内全为返回或抛出时也存在。
3. finally 有独立的正常、返回和抛出路径。自身不能正常完成的 finally 不会让上述路径正常结束。局部模式变量作用域复现这项差异，不改变异常检查、编译或其他数据流的语义。


## 依赖重写的身份

合并后检查所有旧的调用录制，带源码和纯二进制依赖各有一条退步。对接口方法请求正向树，工程继承链需要提前加载的抽象中间类被算了两次。CalleeMethodsTreeStructure.buildChildren 先收集方法体调用，再遍历 OverridingMethodsSearch.search(...).findAll() 的集合，每个重写声明只贡献一次。此处的两种来源是同一个 classfile 上的同一个方法。补充计数断言后复现。按 classfile 路径、成员名和 JVM 描述符恢复已经加载的符号身份；保留不同声明仅显示名相同的累加。

复测带附加源码 40/40 和纯二进制 40/40 再次与实录一致，含两组各自的预期错误。原有的不同声明同名测试仍通过。

## 模式变量的作用范围

用 JDK 21 编译 Java 17 的[条件表达式](../../tests/fixtures/navigation/call-patterns/conditions)和[语句控制流](../../tests/fixtures/navigation/call-patterns/flow)，工程字段和模式变量同名、类型不同，两种类型含同名方法。逐一请求正向调用，再分别反查两类方法。最初分别对上 6/30 和 7/25。树中已有类型引用，缺少的第一步是模式变量的声明及其可见范围。不能把整个 if 或直到方法结尾都标记成新变量的作用域。

* PsiPatternVariableImpl.getDeclarationScope 交给 JavaSharedImplUtil.getInstanceOfPartDeclarationScope 确定可能包含引用的最大区域。具体哪个引用可见，仍由 processDeclarations 的状态确定。PatternResolveState.stateAtParent 从 WHEN_TRUE 起步，跨括号不变，遇逻辑非反转。PsiPolyadicExpressionImpl 只沿短路与的真值和短路或的假值在后继操作数传递。PsiConditionalExpressionImpl 按真假选择分支，三目表达式的外面不接收该变量。
* PsiIfStatementImpl 对分支内的引用分别请求 WHEN_TRUE 或 WHEN_FALSE。对之后的引用，用 LocalsControlFlowPolicy 和 NO_CONST_EVALUATE 构建控制流，两个分支中有且仅有一个能正常结束，且到达该分支的状态与声明相符时才可见。ControlFlowUtil.canCompleteNormally 检查的是到达分支末尾的路径，区分分支内的跳出目标和离开分支的跳转。
* PsiForStatementImpl 的更新和循环主体接收条件为真的状态，PsiWhileStatementImpl 的主体同理。PsiDoWhileStatementImpl 的主体在条件之前。三者在循环之后共用 processDeclarationsInLoopCondition，要求状态不为真且没有 findExitedStatement() 指向该循环的 break。内层循环、switch、带标签的跳转需按实际目标处理。

异常分支另录[16 条](../../tests/fixtures/navigation/call-patterns/attempts)，原先 10 条一致。即使 try 和 catch 都 return，后续仍绑定字段。单独 try-return-finally 正常清理，后续绑定模式变量。对应的字节码有如下组合。

1. PsiIfStatementImpl 构建的控制流片段为当前 if。LocalsControlFlowPolicy.checkCodeFragment 对 catch 形参通过 ControlFlowUtil.findCodeFragment 找到的是方法体等外层代码片段。两者不同，isParameterAccepted 返回 false。
2. ControlFlowAnalyzer.visitTryStatement 在 catch 块之前仅在接受形参时写入该变量。generateUncheckedExceptionJumps、generateThrow 和 addThrowInstructions 对处理块首指令使用相对偏移 −1，修补地址时执行加法。因此这里跳到前一条通往正常出口或 finally 的跳转。在有效的可达 catch 输入中，该路径即使在 catch 块内全为返回或抛出时也存在。
3. finally 有独立的正常、返回和抛出路径。自身不能正常完成的 finally 不会让上述路径正常结束。局部模式变量作用域复现这项差异，不改变异常检查、编译或其他数据流的语义。

三项公开测试从找不到调用方变为通过，完整回放分别为 30/30、25/25、16/16。当前覆盖带显式类型的 instanceof 名字模式。循环条件的恒真判断限于 true 字面量和省略条件的 for，switch 正常完成判断尚未解析穷举枚举，深于 64 层的控制流不推断后继可见性。

## 模式变量的使用与字段

用[六个源文件](../../tests/fixtures/navigation/pattern-inspections)分别请求文件检查和批量检查。已经正确解析调用的版本仍有三项公开测试失败。Names 中两处未使用的声明被同名字段掩盖；Hide 的五个字段遮蔽提示全部缺失；Data 的五个字段全部被建议改成局部变量，IDEA 只报告其中四个。

* UnusedSymbolLocalInspection.visitParameter 按 PsiPatternVariable 分支走 checkUnusedParameter。LocalRefUseInfo.isReferenced 按导航声明找候选并验证 isReferenceTo。忽略名称规则来自 PsiUtil.isIgnoredName，完整匹配 ignore 或 ignored 开头、后跟 ASCII 字母和数字的名字。显式写入也算使用，初始值未读另由 DefUseInspection 检查。
* PatternVariableHidesFieldInspection 委托 LocalVariableHidingMemberVariableInspection.findSurroundingClassWithHiddenField，两个布尔选项均为真。逐层找 findFieldByName(name, true)，用 ClassUtils.isFieldVisible 检查所属类、访问修饰符和包。CommonJavaRefactoringUtil.isInStaticContext 委托 PsiUtil.getEnclosingStaticElement 检查引用位置到当前外围类之间的静态声明。命中时显示当前外围类名，即使字段声明在父类中。
* FieldCanBeLocalInspection.removeReadFields 用 AllVariablesControlFlowPolicy 的 getUsedVariables，最后只保留被实际使用的字段；后续 VariableAccessUtils.getVariableReferences 也按声明取引用。原先在每个成员中重复按拼写搜索，混入了同名局部变量、模式变量甚至异类的成员。

追加两项失败用例。ControlFlowAnalyzer.visitInstanceOfExpression 先访问左操作数，再让 processPattern 生成模式变量的写指令。DefUseInspection 从 DefUseUtil.getUnusedDefs 接收定义和使用关系，模式的初始定义未到达读取且存在外部写入时才报告初始值未使用。条件覆盖后仍有路径能读取原值的反例不报告。原先丢失三条诊断。

另录[字段引用](../../tests/fixtures/navigation/pattern-inspections/Fields.java)与[初始化](../../tests/fixtures/navigation/pattern-inspections/More.java)。checkCodeBlock 对方法、构造器、类初始化块和 lambda 处理各自的控制流。读取发生在确定写入之前时，通常要求字段是不可变类型、常量表达式初始化且当前块没有写入。当前类构造器中已初始化的实例字段有例外。读写交叠的更新、来自其他对象的限定访问和多方法使用会排除。两个分支都写入的字段在汇合后可读，仅一个分支写入的不能保证。第一份复测前 6 条建议中只有 3 条与 IDEA 相同，还缺 5 条。

复测五项公开用例通过，同组 20 项测试通过。三个工程的 16 次检查中，模式变量使用、遮蔽、未使用的初始值和字段可局部化与 IDEA 相同，批量检查按 ID、位置和描述新增 9 条命中、减少 3 条误报。其他检查仍有差异。Jackson、Guava 和 Commons Lang 的 659 个请求无归一化变化。当前对不确定的初始化常量、带注解的字段、嵌套 lambda 和控制流模型无法处理的读写仍保守排除，不声称实现完整的常量求值和闭包分析。

## SDK 父方法与普通库的引用

把[同一调用方](../../tests/fixtures/navigation/call-sdk-object/Aaa.java)从 SDK 放入普通二进制库并附源码。IDEA 对 Bare.equals、Child.equals、ReDeclare.equals 和 ViaInterface.equals 都在该库返回 7 个调用方，其中 aaaRepeated 有两次使用。hashCode 与 toString 各一个，三个重载均为零。两个布局的公开用例修改前一绿一红，普通依赖的结果为空。

复核 CallerMethodsTreeStructure.buildChildren 第 99、114、119 行。用包含起始成员的类求一次搜索范围；原方法与每个最深父方法都在这一范围中用严格签名搜索，再交给 JavaCallReferenceProcessor 处理限定类型。父方法属于 SDK 不能推出其调用方也属于 SDK。Rivo 原先只在选中库成员或覆写普通库成员时搜索普通库，且重建单个库源码的视图时只带上显式父类，漏掉签名模型中的隐式父类。查找范围与签名父链两处都须修正。

六项 SDK 分派测试通过。使用真实 JDK 21 的两个对照工程各发 9 个请求。附源码的普通库分别返回 7、1、1、0、0、0、7、7、7 行，去掉源码关联后均为零。过滤普通库路径后整行与 IDEA 一致，SDK 自身仍有前述限定表达式和初始化器差异。85 个小工程的 1,763 个共同请求只有附源码库的六项变化，三个真实工程的 659 项无变化。Guava 两棵大树分页面复查，size 仍命中全部 371 个调用方，equals 仍多出 5 个 SDK 调用方、缺 2 个。

### 未知类注解与模式边界

工作区测试 `inspection::nested_annotation_and_constructor_qualifiers_are_live_imports` 在增强模式下新报 make() 未使用，两个嵌套名称的导入均被正确保留。回查入口点变更前的 candidate，框架注解检查原先也针对直接所属类。分开严格模式的入口点与隐式使用时，增强模式仅保留了成员自身的判断。复核上面的 UnusedSymbolUtil 和 LocalRefUseInfo，严格模式不能因类上存在普通注解而将所有成员作为入口。按模式验证相同输入，限制增强模式的保守处理仅作用于未使用声明候选。

IDEA 实录中 Config.make、普通自定义类注解的三个方法及一个字段，与无注解对照的三个方法及一个字段均报 unused。复测旧用例和新增的双模式反例，15 项入口相关测试通过。严格模式未改变。

## SDK 源码与 5,000 次访问限制

再次核对 CallHierarchyAnalyzer.namedDescendants 的栈遍历和 CallerMethodsTreeStructure.buildChildren。前者只用于[确定起始元素](navigation/call-target.md)，按访问的 PSI 元素数截断，在这一阶段必须保留空白、注释和隐式节点对应的计数。后者已知道选中的方法，用 MethodReferencesSearch 和语义验证查找调用方。没有相同的截断条件。

一组入向调用树的 CPU 采样共 3,430 次，其中 411 次经过 java::visits::index。源码范围检查显示 owner_position 只供起点搜索的 descendants 读取。SDK 附件中的独立临时调用方视图通过已选中的方法、类文件描述符或源码编号定位声明，再做限定类型与引用解析，不调用该搜索入口。仅在这种视图里试验省去位置计数。项目索引与用于选起点的依赖声明仍保留计数。

同一批 Java 输入包括 JDK 21 src.zip、测试夹具、临时工程和三个大项目。按文件交替执行完整提取和调用方提取，逐项校验后者的位置数组为空，前者删除此数组后比较整个序列化结果。18,308 个文件，239,651,890 字节，有 3,075 个文件原本保存位置，其他数据零差异。累计提取时间由 42,782 降至 36,755 毫秒，未计序列化，测试期间有其他编译负载，不能直接当作服务耗时。25 项语法测试通过，包括超过 5,000 次遍历限制的类。Guava 18 个分页和同一普通库的 9 个请求交替两轮，冷、热响应摘要均未变化。

### 解析范围与父类链

Guava 两棵树请求 18 页共四遍，热进程采样 1,230 次中，普通成员选择经过 member 466 次、lineage 274 次。复核 JavaClassSupersImpl.getSuperSubstitutorWithCaching，父类在指定搜索范围查找，应用声明级替换后需要与接收者携带的类型实参组合，原始类型走擦除。ScopedClassHierarchy.getHierarchy 用 PsiClass 加 GlobalSearchScope 区分范围，对 PsiModificationTracker.MODIFICATION_COUNT 建立失效依赖，匿名类单独构造。

先在改动前通过[同一服务实例的连续请求](../../crates/engine/tests/analysis/calls/inference.rs)。Items&lt;First&gt; 和 Items&lt;Second&gt; 对同一方法触发不同返回类型替换，改另一文件将父类实参固定为 Second 时两个站点都应选择 Second，改回时恢复。只在不可变快照内复用已完成普通成员查找所需的父链，保留原始类型、实参、捕获、外围类型和本地类身份，跳过外置候选目录。签名搜索有独立的 Object 和类型变量规则。

同一源码窗口仍限 12 个文件、384 KiB，单个超过窗口的文件单独解析。较大的文件先被工作线程领取，最后按归档顺序提交，符号编号、语义批次和错误选择都不受完成顺序影响。最多临时增加 3 个线程，单核和不足 32 KiB 的批次串行。无法创建辅助线程时，已有线程继续处理剩余任务。原有跨窗口、超大文件、取消检查通过。

只改变这一调度，在 JDK 21 上从空缓存开始对普通库的 9 个请求交替 3 轮。以各轮中位数比较，合计从 10,475 降至 7,034 毫秒，峰值常驻内存从 94.8 增至 103.4 MiB。每一轮冷、热请求的完整响应均未改变。热请求命中语义结果缓存，时间波动不应归因于并行解析。

成员链按最多 1,024 项和 2 MiB 估算有效载荷限制。139 项调用测试通过。对比前一步并行读取版，Guava 18 页三轮交替冷跑总时长中位数 7,517.27 → 7,228.41 ms，热跑 1,416.30 → 1,341.62 ms，热跑峰值 RSS 中位数 138.62 → 139.40 MiB。热跑最慢一页 233.42 → 232.09 ms，不能推断逐页都有提速。

合并专用源码解析、限并发批次和成员链复用后，与加入这三项前的版本比较。Jackson、Guava 和 Commons 依次 210、210、239 次请求，含 Commons 的四次同类歧义错误。三轮交替冷、热跑响应逐请求校验通过。总时长和进程峰值 RSS 的中位数如下。

| 工程 | 冷跑 ms | 热跑 ms | 热跑 MiB |
| --- | ---: | ---: | ---: |
| Jackson | 2,274.89 → 2,235.42 | 1,506.04 → 1,414.64 | 91.43 → 92.62 |
| Guava | 8,953.97 → 7,654.36 | 2,041.59 → 2,044.75 | 143.94 → 152.70 |
| Commons Lang | 8,926.03 → 8,096.00 | 3,225.45 → 3,268.70 | 187.69 → 191.35 |

## Javadoc 的候选与可访问性

用两个二进制库、两个项目源码根交叉验证普通与测试范围，另含缺失的类、缺失和重载的方法、本类私有成员、子类访问、嵌套类。共 12 个文件，分别取 get_file_problems 和 lint_files。主源码中链接测试库的 public 方法，IDEA 在类名和方法名处都返回 ERROR，说明已找到而不可访问。传错参数时只有类报不可访问，成员改报找不到。测试源码中同样的正确调用没有提示。项目内测试类和外部测试 JAR 行为相同。

1. PsiJavaCodeReferenceElementImpl.getKindEnum 给普通类中的 Javadoc 选择 CLASS_OR_PACKAGE_NAME_KIND。PsiPackageImpl.processDeclarations（894950f4c796，第 452–471 行）先在 place.getResolveScope() 中按短名找类，只有为空且引用在 Javadoc 内才用 allScope() 重试。JavaResolveUtil.isAccessible 在引用位置位于文档时跳过一般修饰符检查。
2. PsiDocMethodOrFieldRef.getScope 解析类限定符，findMethods 根据方法签名和替换筛选；没有参数表的引用可能返回多个重载。其 resolve 只在结果唯一时返回单项，multiResolve 返回所有候选。
3. JavaDocReferenceInspection.visitRefElement 和 visitRefInDocTag 分别处理类和成员。getResolveErrorMessage 对空候选报无法解析。对多候选要求全部可访问。isAccessible 使用文档所属声明作为上下文，先用 PsiResolveHelper 检查成员修饰符，再检查上下文的搜索范围是否包含声明文件。一个私有重载可导致省略签名的链接报错，即使某个公开重载可用。
4. 原实现仅通过 javadoc_type_exists 检查限定类的存在性。它遇到编译范围内的类时放过所有签名，对测试范围内的二进制类同时误报类和成员缺失，对项目测试源码则误认为类型可访问。检查 Javadoc 时扩大候选集不能改变编译、代码调用或改名所见的范围。
5. JavaRecursiveElementWalkingVisitor 在已有遍历中调用父类 visitDocTag 时，WalkingState 只标记下钻。当前元素的 visitRefInDocTag 先登记成员，后续访问子元素再处理限定类。InspectionProblemHolder.reportAddedDescriptors 取单次访问追加的子列表，LocalInspectionsPass 按批 addAll。跨检查器由 InspectionRunner 并行执行，DaemonCodeAnalyzerImpl.runMainPasses 合并各 pass，LintFilesAnalysisSupportKt.createLintFileResult 保持迭代顺序。不能把某次并发收集的全局次序当作固定源码排序。

首轮独立检查在第一组 12 个文件里匹配 lint_files 的 JavadocReference 223/223，额外项 0，12 个文件该检查器的返回次序一致。所有检查器一起算的两种工具整包一致 10/24。扩展到其他语法后仍有差异。

### 参数、标签值和嵌套类型

另加 9 个文件共 18 次实录。复核以下路径后再扩展正反例。

* JavaDocParser.parseSeeTagValue、parseMethodRef 创建外层引用和独立的 DOC_TYPE_HOLDER，参数里只取类型，跳过可选参数名。JavaDocReferenceInspection.visitTypeElement 对最内层数组元素的引用做检查，原始类型下的泛型实参没有逐个追加诊断。签名匹配仍保留实参。visitRefInDocTag 用引用的原文产生含参数的错误文本，包括跨行的换行和星号。缺失的 @throws 和 @exception 类型也接受检查。
* @value 在 Java 5 起使用允许裸字段的 parseSeeTagValue。ValueDocTagInfo.checkTagValue 只处理能唯一解析的目标。依次要求字段、static、存在可由 JavaConstantExpressionEvaluator 求值的初始化式。被引用的字段本身不必 final。值检查指向整个标签值，无法解析或不可访问的成员仍指向成员名。
* PsiDocMethodOrFieldRef.getAllMethods 使用 processDeclarations 遍历方法。接口排除声明在 Object 上的方法，显式重声明仍参与选择。类型查找不可把由 SDK 的外层源码路径推测出的 '$' 文件名当作已存在的类。若嵌套类不存在，例如把字段写成类名，仍要报告未解析并继续同文件其他检查。

### 省略井号、逐层覆盖和隐式方法

新增 13 个文件。PsiDocReferenceHolderImpl.getReference 优先使用子节点的类或包引用，失败后委派给 PsiDocMethodOrFieldRef。此处检查 resolve()，只有一个同名方法或字段才能解析。带井号时检查 multiResolve()，可有多个候选。误报出现在 Guava 一个没有井号的私有方法链接。对照组还验证了字段、多个同名方法、括号、同类私有成员、嵌套名和包名。

PsiDocMethodOrFieldRef.findMethods 对每个未过滤的方法，即使自身签名未命中，仍用 getHierarchicalMethodSignature(method).getSuperSignatures() 隐藏**直接**父方法。被隐藏的方法本身不再参与过滤。PsiSuperMethodImplUtil.mergeSupers 按方法嵌套保存父签名。独立构造一至五层泛型声明，每层覆盖同一个方法。子类继承到的最近一层替换为 String。仅当前两层存在时 #accept(Object) 不能解析，第三层开始又可通过擦除匹配。多接口菱形需要逐继承路径取直接父声明。原实现对所有祖先做传递覆盖过滤，丢失第三层候选。

PsiClassImplUtil.getSuperClass、getEnumSuperType 解析隐式父类和 Enum&lt;自身&gt;。ClassInnerStuffCache.calcMethods 为枚举添加合成的 values 及 valueOf 方法。测试包含 Object 自有方法、接口、记录组件、枚举隐式方法及错误参数。

### 引用持有者与参数类型的词法边界

五个文件的补充对照及三个未见文件显示，外层引用与方法参数不共享全部词法状态。_JavaDocLexer 在 DOC_TAG_VALUE 遇到小于号时进入 DOC_TAG_VALUE_IN_LTGT，最外层右尖括号后回到 COMMENT_DATA（第 500–525 行）。泛型限定类的井号后缀不再产生方法引用，类型参数自身仍可产生 Java 类型元素。签名括号内使用 DOC_TAG_VALUE_IN_PAREN，JavaDocParser.parseMethodRef 遇到类型后略过参数名。井号后不是名称令牌时，方法引用就地结束，随后可识别的引用仍会被访问。模块、数组括号不属于 PsiJavaCodeReferenceElement 的报错文本。关键字不是 Java 引用元素。

PsiDocMethodOrFieldRef.getReference 在初始接收类失败后依次尝试包含类，对有显式限定的成员也如此。JavaResolveUtil.canAccessProtectedMember 用 InheritanceUtil.isInheritorOrSelf，JavaClassSupersImpl.getSuperClassSubstitutor 对 Object 直接给空替换，接口也可作为检查上下文。RecordAugmentProvider.getAccessorsAugments 通过记录头生成访问器，getCanonicalConstructor 在没有显式规范或紧凑构造器时按组件列表构造参数。

ValueDocTagInfo 检查 JavaConstantExpressionEvaluator.computeConstantExpression 的结果。ConstantExpressionVisitor.visitConditionalExpression 先要求两臂可以求值；visitReferenceExpression 限制限定符为包或类型，排除枚举项并防止循环；visitPrefixExpression 处理正负号、按位取反和逻辑非。字节码字段应读取 ConstantValue，不执行初始化代码。

_JavaDocLexer 的 inValueTag 产生 DOC_TAG_FORMAT_STRING 后回到 TAG_DOC_SPACE。未加引号的 %04d、%x 等格式串不占字段引用。取 3 个文件覆盖带格式与不带格式的字段、缺失字段、编译字段和源码表达式。

StubBuildingVisitor 对非有限浮点数写出二元除法初始化式。ClsParsingUtil.psiToClsExpression 构造 ClsBinaryExpressionImpl。JavaConstantExpressionEvaluator.computeConstantExpression 第 90–112 行在 PsiCompiledElement 分支直接 handle 根，只有前缀表达式先存操作数。二元表达式没有已存的两侧值，直接检查这样的编译字段初始值会失败。源码的 0.0/0.0 递归求值，另有 ClsFieldImpl.computeConstantValue 对特殊浮点字段给出变量值。三个路径的结果分别验证。

### 声明次序与签名中断

另取含字段、方法和嵌套类的三个文件。两个顺序对照中，成员声明的 JavadocReference 都先于所属类。InspectionRunner 通过 Divider.divideInsideAndOutsideAllRoots 分组。Divider 第 113–150 行先遍历所有子元素，再将当前元素加入列表。InspectionProblemHolder.reportAddedDescriptors 按元素上报。保留每条诊断自己的高亮区间，同一检查器按所属声明的结束点组织，各声明内维持原有引用次序。其他检查器并行运行，跨工具的相对顺序不能由这个结论推断。

JavaDocParser.parseMethodRef 第 758–811 行要求井号后的首个令牌为 DOC_TAG_VALUE_TOKEN。括号内在 TAG_VALUES_SET 以外的令牌前关闭成员及参数列表。_JavaDocLexer 的 DOC_TAG_VALUE_IN_PAREN 在问号处离开该集合。方法高亮保留截断前的精确文本，残缺泛型的类型按实际可解析的类型元素绑定。后续单独的引用持有者还会接受检查。

ConstantExpressionVisitor.visitClassObjectAccessExpression 第 592–602 行返回操作数的 PsiType，有解析结果时重建类型。JavaDocInfoGenerator 第 2640–2657 行将求值结果转成字符串。对照类和基本类型的类字面量，检查器均接受，快速文档分别显示 PsiType:String 和 PsiType:int。

补充样本含四个请求。按 REA 解出的 _JavaDocLexer 的 ZZ_LEXSTATE、ZZ_CMAP、ZZ_TRANS 与 ZZ_ACTION 还原括号态的令牌类别。问号、竖线、与号等产生 BAD_CHARACTER。字母、标识符首字符、ASCII 数字、点、连字符与方括号构成值令牌。逗号、尖括号和空白继续参数列表。截断到 List< 时未读取类型实参，Map<String, 已有一个实参，因而两种签名分别走擦除与精确匹配。截断后仍可有多个单独的引用。类字面量用嵌套类简单名并保留数组维度。

### 引用检查回放

新增 19 个公共接口测试，和已有 4 个标签测试一起通过。11 组临时工程共 50 份文件，逐条比较 lint_files 中 inspectionId 为 JavadocReference 的完整对象，包括出现次数、位置、文本、严重性和同检查器内的顺序。535 条均相同，50 份顺序一致。拆分声明收集、可访问性判断和测试后，110 份完整响应保持相同。这里仅评价该检查器。全部检查器合并后匹配 792 条、额外 0 条、缺 124 条，其中无 inspectionId 的 ERROR 缺 44 条。快速文档 8/10 完全相同，另两份涉及截断后标签。

### 类型片段错误与快速文档的标签

再录两份含行内链接、块标签和抑制注解的 Java 文件，共九个请求。连同前一组，出现三种不同的输出来源。

- JavaDocParser.parseMaybeGenericType 在方法签名内折叠 DOC_TYPE_HOLDER，在类引用处折叠 DOC_REFERENCE_HOLDER。JavaDocElementType 的惰性片段回到 JavaDocParser.parseJavadocType / parseJavadocReference。ReferenceParser.parseReferenceParameterList 第 276–307 行若读不到类型就报告 expected.identifier，接着仍要求右尖括号或逗号。嵌套列表各生成自己的错误节点。DefaultHighlightVisitor 第 47–59 行按 PsiErrorElement 报出，未受 JavadocReference 的抑制控制。JavaErrorVisitor.visitKeyword 调用 TypeChecker.checkIllegalVoidType。返回类型与 void.class 是允许的位置，文档里的类型引用不在此列。
- JavadocDeclarationInspection.checkForBadCharacters 第 333–340 行逐个报告 DOC_COMMENT_BAD_CHARACTER。括号与尖括号内使用不同的词法状态。问号只在后者能作为合法的通配符，方括号只在前者能作为参数类型的一部分。两个 inspectionId 的抑制开关独立。
- JavaDocInfoGenerator.generateLinkValue 先用 getRefElement 确定引用，再用 getLinkLabel 合并其后的数据元素。PsiInlineDocTagImpl.VALUE_BIT_SET 包含坏字符，PsiDocTagImpl 的集合没有它。参数范围内的空白不属于数据元素，回到注释正文后保留标签内的空格。JavaDocUtil.findReferenceTarget 对缺少右括号的成员直接返回空结果。快速文档使用标签文本，引用检查仍可按已生成的类型元素匹配。

进一步录制的两个文件把类型引用、嵌套形参和链接标签分开。JavaDocParser.parseJavadocReference 传入 diamonds=true，parseJavadocType 的 flags=7 不含位 8。ReferenceParser.parseReferenceParameterList 把相应位传给第一个类型，消费逗号后清零，parseTypeInfo 只在启用该位且当前令牌为 GT 时允许空实参。List<> 和 List<List<>> 作为类引用均可，Map<String,List<>> 的第二项会产生缺失标识符错误。

LocalRefUseInfo.visitReferenceElement 第 773 行起独立注册嵌套的类引用。类引用的泛型实参及其通配符上界能使用类型，闭合尖括号后的标签文本不能。JavaDocUtil.getMemberLabelText 第 466–501 行对类型名再次调用 getLabelText。PsiResolveHelperImpl.resolveReferencedClass 通过 createReferenceFromText 解析类名，显示最短类名。JavaDocUtil.findReferencedMember 在解析前以逗号分割，类型片段中的逗号也会拆开。这个分割方式只适用于展示，检查器沿用类型持有者。

复测 13 组，54 个文件各请求 get_file_problems、lint_files，另作 17 次 get_symbol_info。581 条 JavadocReference 的完整对象、次数和同检查器内顺序均相同，17 份快速文档完整相同。合并所有检查器后，lint_files 中 1,013 条相同，无额外项，仍缺 53 条。未命中项包括 11 条冗余重写、9 条未使用、7 条 JavadocDeclaration、5 条除零和 2 条继承签名冲突。缺失的第三条 ERROR 是标记移除的 finalize()。47 项相关公共接口测试通过。绑定最短类型名需要与实录一致的项目 SDK 配置；未配置的普通目录仍按原有模式处理。

在 91bd1a8 的发布版上，与改动前的相同请求逐项比较，Jackson 和 Guava 的文件检查各多命中 2、6 条。Commons Lang 及其补充文件有 10 条由找不到符号改为不可访问。原先命中的诊断、符号查询与调用查询均保持。更完整的汇总见[兼容基线](../MCP_COMPATIBILITY.md)。

### 主源码与依赖闭包

全量回归中两个 Maven 工程误报本模块正式源码不可访问。用相同的源码目录、同一组主源码和测试源码、项目 SDK 和 pom.xml 另作三文件录制。IDEA 的 package-info、普通类和测试类共六个 JavadocReference，Rivo 多了 17 个本模块正式源码的不可访问错误。

JavaResolveScopeProvider 第 63–68 行以当前模块及 includeTests 创建查找范围，ModuleWithDependenciesScope.RootCalculator 第 181–222 行对 ModuleSourceOrderEntry 和 ModuleOrderEntry 都取 SOURCES。ModuleScopeUtil.getOrderEnumeratorForOptions 第 48–70 行从当前模块的 orderEntries 开始，按选项限制 productionOnly。Rivo 的 IDEA 模型以当前模块为队首，其他构建模型使用的 ProjectModel.transitive 在返回前移除起点。应在构造编译范围时加入起点，保留通用依赖查询的原有含义。主源码和测试源码必须各自覆盖同模块、私有成员和缺失声明。

补齐编译范围后新增的 Maven、Gradle、普通目录对照均通过。连同引出问题的两项旧测试及依赖层次与文档检查，40 项通过。新增实录中的 17 条误报全部消失，保留 6 条正确错误。14 组共 57 个文件的 587 条 JavadocReference 内容和次序相同，快速文档 17/17 完全一致。

## API 签名中的类型可见性

取两组相同源码，一组带模块声明，另一组移除声明。再取两组相同的带模块声明的源码，分别启用默认配置和指定检查包可见成员的配置。Java 17 编译通过。34 个文件共 68 次请求，按 lint_files 的真实 inspectionId 分离目标规则。四组分别报告 54、47、42、6 处。

- ClassEscapesItsScopeInspection（fd11dec28f82）第 49–102、179–206 行。短名为 ClassEscapesItsScope，getID 为 ClassEscapesDefinedScope。getExportingMember 只从类型元素或引用列表出发，穿过泛型参数、类型上界等结构，要求直接到达方法或字段。检查每个绑定到类的引用，排除类型形参、私有成员及私有外层。类型声明的继承列表、局部变量和注解本身不属于暴露签名。
- 第 259–293 行。普通可见性只比较成员、直接包含类及目标类型各自的修饰符，要求前两者都严格大于目标。包含类需要限定名。包可见类的公开成员也可暴露私有类型，包可见外层的公开嵌套类不因此改变自身修饰符。接口成员和嵌套类要考虑隐含的 public。
- 第 329–387 行。Java 9 起仅对显式导出本包的模块启用模块检查，包括限定导出。检查成员及其每层外类，要求 public 或非 final 容器的 protected。只对同一模块源码中的非 API 类型报告未导出，命中后跳过普通规则。JavaPsiModuleUtil.findDescriptorByModule 按测试源与正式源分别查找模块描述符，沿用模块入口检查的源根判定。
- ProblemDescriptorUtil.extractHighlightedText（7cbd299b605c）取引用全文前 100 个 UTF-16 单元，过长加省略号，再折叠空白。内部类型参数的引用先于包含它的外部引用上报。InspectionProfileEntry 由短名称取得配置，JavaInspectionSuppressor 使用抑制 ID，JavaSuppressionUtil 第 238 行起只在 PsiStatement 上查找前置行注释，再查变量和文档宿主的注解。声明前的行注释和声明上的注解在实录中行为不同。

### 可见性的首轮结果和新增反例

Linux 原工作区的 vs1 在 visapi、visplain、visdetail、visopts 四组的 34 个文件上，目标检查的 149 条诊断和顺序均与录制一致。随后加入 vistypes 的 6 个文件，命中 31 条，漏报 0 条，多报 2 条，5 个文件的顺序相同。两条多报都在 [Suppress.java](../../tests/fixtures/inspections/visibility/types/api/Suppress.java) 中，分别是第 5 行的文档标签和第 7 行的常量引用。第 9 行直接拼接的表达式和第 15 行相邻的未注解形参在 IDEA 中仍有诊断。

回归输入见 [visibility](../../tests/fixtures/inspections/visibility)，入口见 [recorded.rs](../../crates/engine/tests/analysis/java_inspections/visibility/recorded.rs)。40 组文件断言同时检查 lint_files 和 get_file_problems。前者按检查标识筛选，后者未返回标识，按两种描述筛选。两者核对行、列、严重程度、完整描述及相对顺序，只统计这项检查。恢复工作区时依据保存的输出和源文件重建这些期望值。visopts 保留了六条命中及七个文件顺序一致的汇总，明细按声明位置重建。超长类型显示按截断规则复原。以下补充用例由实现推导，尚待独立实录。

同一 IDEA 构建的社区源码（idea/263.8311.190）与读取的字节码相互核对。

- [JavaSuppressionUtil](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/JavaSuppressionUtil.java#L77-L115) 先找 java.lang.SuppressWarnings，再取首个属性的标量或一层数组。仅接受值为字符串的字面量和可求出字符串常量的变量引用。直接拼接的表达式不属于这两个分支。
- [PsiFieldImpl](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-impl/src/com/intellij/psi/impl/source/PsiFieldImpl.java#L315-L335) 在声明上下文中检查 final、基本类型或 String 及初始化器。对常量的引用须经过这些门槛，文档中直接查询字段初始化器是另一个入口。
- [JavaSuppressionUtil](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/JavaSuppressionUtil.java#L117-L184) 检查文档宿主及其外层声明。每份 Javadoc 只考察 findTagByName 找到的第一个 noinspection 块标签。行内代码示例不构成块标签。
- [SuppressionUtil](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/platform/analysis-impl/src/com/intellij/codeInspection/SuppressionUtil.java#L37-L80) 对最近一条 PsiStatement 取跳过空白后的前一个兄弟，只识别匹配语法的行注释。逗号列表后的说明不属于 ID。[JavaSuppressionUtil](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-analysis-impl/src/com/intellij/codeInspection/JavaSuppressionUtil.java#L221-L250) 还会检查变量及其文档宿主。故需分别验证嵌套语句、同一行的第二条语句、相邻声明、同名自定义注解和全限定名。

### 注解类型中的成员记录

Linux 上最后一次相关测试为 21 项通过、1 项失败。将三种声明组合后，[@interface 中直接声明 record 的输入](../../tests/fixtures/inspections/visibility/annotation-member/Surface.java) 出现语法树错误，文件检查停在语法诊断。REA 读取的 DeclarationParser（9cc2d0078c8e）第 209–210、262–281、409–419 行在 ANNOTATION_INTERFACE 上下文也识别 record。对照 [tree-sitter-java 0.23.5 的 annotation_type_body](https://github.com/tree-sitter/tree-sitter-java/blob/v0.23.5/grammar.js#L1039-L1051)，成员候选缺 record_declaration，而 interface_body 含此项。

[组合输入和原始九个断言](https://github.com/PieceOfFall/Rivo/commit/67f6e548550868a5efce74e8e0b88057781d7e09) 保留在中间提交。对应测试名为 annotation_methods_and_final_types_match_their_psi_modifiers。第 3、4、5、6、10、14、16 行期望模块未导出，第 11、15 行期望普通可见性告警。前三类声明单独出现时可由 Headers.java、Kind.java 和 Records.java 复核。当前检查用例把记录放入独立文件并逐项保留这九处签名断言，不能据此认定组合输入已通过。语法层差异需要独立处理，检查器不跳过语法错误。

### 抑制规则的共用入口和验证边界

用同一构建的社区源码继续核对实现。[AnnotationUtil](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-api/src/com/intellij/codeInsight/AnnotationUtil.java#L121-L165) 按完整限定名取第一处匹配，[PsiAnnotationImpl](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-impl/src/com/intellij/psi/impl/source/tree/java/PsiAnnotationImpl.java#L92-L112) 同时核对短名和限定名。[PsiJavaCodeReferenceElementImpl](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-impl/src/com/intellij/psi/impl/source/PsiJavaCodeReferenceElementImpl.java#L345-L388) 按限定符和解析目标拼装规范名称。源码中限定名之间的注释与空白不属于名称。[PsiLocalVariableImpl](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-impl/src/com/intellij/psi/impl/source/tree/java/PsiLocalVariableImpl.java#L158-L169) 和字段一样检查 final 和类型。

[PsiLiteralExpressionImpl](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-impl/src/com/intellij/psi/impl/source/tree/java/PsiLiteralExpressionImpl.java#L114-L130) 先按字面量种类取内容。[BasicLiteralUtil](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-frontback-psi-api/src/com/intellij/psi/BasicLiteralUtil.java#L50-L102) 和 [PsiLiteralUtil](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-psi-api/src/com/intellij/psi/util/PsiLiteralUtil.java#L463-L500) 处理文本块的首行、缩进和尾空白，随后 [CodeInsightUtilCore](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/platform/core-impl/src/com/intellij/codeInsight/CodeInsightUtilCore.java#L123-L295) 处理转义，包括八进制、Unicode 和续行。直接在注解上写两个相加的字符串时，外层仍是表达式。

Rivo 在构造每个 Java 文件的检查上下文时收集声明范围，按声明标识缓存引用到的常量值。库字段只从当前编译范围读取 ConstantValue，字段说明与注解引用复用相同的求值和字面量解析逻辑。行注释按最近语句回查，声明规则按覆盖范围检查。早期过滤与最终诊断使用相同的范围和 ID。Kotlin 的前一行匹配逻辑不变。没有在运行时引入 Java 进程。

**复测状态** 以上后续改动尚未在恢复后的仓库用 Rust 执行。独立读取 0.23.5 的词法和语法表，28 份常规输入有可接受的解析路径。根据声明签名的节点类别、范围、UTF-16 截断和访问顺序，40 组 180 处预期位置均可在树中定位。组合样例在第 13 行第 17 列的参数类型前已无可用路径。此静态检查未运行 Rust 解析器、解析类型绑定或判定是否抑制，不计作工具命中数。恢复后先运行以下命令，再重复同一批项目和请求。

```sh
cargo test --locked -p rivo-java literal::tests
cargo test --locked -p rivo-inspect suppression
cargo test --locked -p rivo-engine --test analysis java_inspections
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked --bin rivo
```

### 检查注册名与抑制 ID

在原 Linux 的 erase 工程中，用 `lint_files` 检查 [Classes.java](../../tests/fixtures/inspections/usage_search/Classes.java)。第 19 行第 21 列的 `Raw use of parameterized class 'Superclass'` 在 IDEA 2026.3.1 返回 RawUseOfParameterizedType，Rivo 的 sem22 返回 rawtypes。仅比对行列和描述会漏掉这个差异。

[Inspections.xml](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-backend/resources/META-INF/Inspections.xml#L565-L570) 注册的 shortName 是 RawUseOfParameterizedType，suppressId 是 rawtypes，alternativeId 是 RawUseOfParameterized。[检查类本身](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/java/java-impl-inspections/src/com/intellij/codeInspection/miscGenerics/RawUseOfParameterizedTypeInspection.java#L91-L100) 也分别返回后两个值。[LocalInspectionTool](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/platform/analysis-api/src/com/intellij/codeInspection/LocalInspectionTool.java#L64-L84) 将 getID 用作抑制 ID。[InspectionProfileEntry](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/platform/analysis-api/src/com/intellij/codeInspection/InspectionProfileEntry.java#L200-L208) 先查询主 ID，再查询不同的备用 ID。[合并检查](https://github.com/JetBrains/intellij-community/blob/4b617a2f46d20008637576a9ca9a26481d68fd7e/platform/analysis-api/src/com/intellij/codeInspection/InspectionProfileEntry.java#L97-L127) 才会回查旧名称。此检查无对应的合并器。配置项和对外 inspectionId 用 shortName，源码的注解和注释按抑制 ID 匹配。

[公开测试](../../crates/engine/tests/analysis/java_inspections/registration.rs) 保留录制输入，分别检验主 ID、备用 ID、短名、参数化类型和配置开关。既有 Collection 用例的描述不变，ID 期望据上述双方原始输出修正，另断言不会返回抑制 ID。这一组还需原生复测。

### 声明抑制范围的查询成本

[声明范围索引](../../crates/inspect/src/suppression/declarations.rs) 沿用 JavaSuppressionUtil 的声明宿主和 ID。行注释仍按最近的语句查找。小于 32 项时保留旧的前缀扫描。32 是工程成本选择，不是 IDEA 限额。较大的集合按起点排序，每项存一个指向左侧最近的结束位置更晚的条目的下标。若当前项已经结束，被跳过的条目也全部结束。若仍覆盖查询位置而 ID 不匹配，只退一项，同范围多值、嵌套及交叠均可继续命中。排序后的建表工作为线性，每项增加一个 usize，每次查询无需新分配。

在独立模型中比较旧谓词与新算法。原算法按访问的范围计数，新算法计算二分谓词调用及反向访问，每次建表的结束位置比较单计。二分循环参考 [Rust 1.100.1](https://github.com/rust-lang/rust/blob/1.100.1/library/core/src/slice/mod.rs)。三组等距输入均在 2,048 个位置各查一次，另测 240 组任意交叠范围及 10 份仓库输入中的注解宿主范围。总计 488,472 次布尔结果一致。测试范围不涉及常量解析或绑定。

| 输入 | 查询次数 | 原范围访问 | 新查询访问 | 建表比较 |
|---|---:|---:|---:|---:|
| 2,048 个相邻声明 | 2,048 | 2,099,540 | 27,988 | 2,047 |
| 同组加覆盖全体的外层声明 | 2,048 | 1,402,197 | 31,400 | 4,095 |
| 同组每个范围两个 ID | 2,048 | 4,196,691 | 31,060 | 4,095 |
| 任意交叠范围 | 466,560 | 9,822,167 | 8,321,359 | 34,506 |
| 已有小文件的范围 | 15,768 | 26,462 | 26,462 | 0 |

每次访问的代价不同，这些计数不能推导执行时间或 RSS。需用 `cargo test --locked -p rivo-inspect suppression` 和 `cargo test --locked -p rivo-engine --test analysis java_inspections::registration` 运行原生等价测试，并在相同构建条件下复测响应和性能。
