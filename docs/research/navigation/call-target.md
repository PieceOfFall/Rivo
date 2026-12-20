# 调用树如何确定根节点

参考构建为 IntelliJ IDEA 2026.3.1，IU-263.8311.190。这里区分四个概念。PSI 是 IDE 中的程序结构模型。查找阶段交付 PSI 元素，语言提供器挑出可以进入层级视图的目标，MCP 为目标生成可比较的符号，渲染时又会生成较短的可读签名。相同的可读签名不保证目标相同。

## 入口与请求

`AnalysisToolset.analyze_calls` 进入 `CallHierarchyAnalysisSupportKt.analyzeCalls`。`symbolFqn` 去掉首尾空白，保留内部字符。`depth` 和 `childOffset` 非负，`maxChildren` 和 `maxNodes` 为正，空的 `treePath` 等价于空列表。校验数字后拒绝空白名称。`timeout` 以毫秒交给协程。前置校验通过后，非正值使 withTimeoutOrNull 直接返回空，工具把修剪后的查询名写入普通超时文本。取消和参数校验另有分支，见[同版字节码复核](../phase1/calls-entry.md)。

## 首次去重按 PSI 元素进行

`CallHierarchyAnalyzer.resolveTargetPsiElements` 使用保留插入顺序的表。每条记录携带 `matchedInputPattern`。同一个 PSI 再出现时保留首次位置，把标志做逻辑或。下表中的位置是此构建 JVM 方法内的字节码偏移，均为调用 `resolveTargetPsiElements$addCandidates` 的位置。

| 顺序 | 偏移 | 输入与查找 | 标志 |
|---|---:|---|---|
| 1 | 226 | 原请求的各个名称变体，按顺序交给 `QualifiedNameProviderUtil.qualifiedNameToElement` | 真 |
| 2 | 336 | 截去第一个 `(` 起的所有文本，用完整剩余串走类和符号模型 | 真 |
| 3 | 491 | 在上一步的串中取最后一个点之后的部分。与上一步不同时，重新搜索类和符号 | 假 |
| 4a | 655 | 能拆成带参数的所有者和成员名时，先找所有者，再枚举同名后代 | 真 |
| 4b | 810 | 无法拆分时按原始请求查类型，只接受限定名相等的类型 | 真 |

第 1 步有结果时仍然执行后面的步骤。第 4 步只走其中一条。第 3 步的分隔符只有点，不能提前把 `#` 和 `$` 全部替换成点。

### 名称变体

1. `singleLine` 将每个 CR 和 LF 各换成一个空格，再修剪两端。`removeValueParameters` 从第一个左括号直接截断，无须找到右括号。
2. `qualifiedNameLookupVariants` 使用有序集合，放入完整串和去参数串。随后遍历 `memberSeparatorVariants`，对每项再次放入本身和去参数串。分隔符变体依次是输入、存在 `#` 时把所有 `#` 改成点、用 `#` 替换**原始去参数串内**最后一个非首尾的点并保留原参数。每次向限定名提供器查询可以返回零个或一个元素，单个变体查找失败不会取消其他变体。
3. `parseCallableSignature` 要求原串包含左括号，而且去参数串的最后一个点不能在首尾。按此点切出所有者和可调用名称，参数尚未参与筛选。`org.lib.Sub#eval(java.lang.Object,int)` 这一分支拿到的所有者是 `org.lib`，名称是 `Sub#eval`。同一请求在第 1 步还会尝试 `org.lib.Sub.eval(java.lang.Object,int)`。
4. `findTypeCandidates` 在类模型中查找，再对规范化元素的限定名做相等判断。`namedDescendants` 从所有者本身开始，栈按子节点逆序压入，从而按源码子节点顺序深度优先访问。对每个所有者最多访问 5,000 个节点，每次检查取消，根节点本身不入选，取子节点失败时当作空列表。这里的 5,000 是访问次数，和查找窗口分开计数。

## 每次模型查找的名额

`findChooseByNameCandidates` 去除重复和空白模式。`findSymbolCandidates` 提供 `GotoClassModel2`、`GotoSymbolModel2` 两个模型，`findTypeCandidates` 仅提供前者。顺序为外层模型、内层模式。每对组合构造 `FindSymbolParameters`，允许库成员，使用模型转换后的完整及本地模式，启动前计算 `remaining = 500 - 已合并元素数`。

每轮使用独立的有序集合。元素经过 `toPsiElement` 后才加入该轮集合。达到剩余名额时让提供器停止，然后把本轮集合并入共享的有序集合。如果提供器已中断或共享集合达到 500，就结束本次查找。重复项可以占用下一轮名额，跨轮合并后不会补齐。第 2、3 步分别启动查找，各自有 500 的窗口。之后的类型查找也有独立窗口。

`riv` 的 JDK 8 实测来自 `java8-unqualified`。第一轮 105 项。第二轮上限 395，返回 40 个已出现的类、209 个字段、131 个编译方法、15 个源码方法。第二轮已中断，合并后共 460 个元素。再经过语言提供器和可调用条件，最终 146 个候选。先从索引中去掉字段、提前跨轮去重或只按方法计数都会改变此请求的结果。

## 从 PSI 到候选

`resolveCallHierarchyTarget` 以当前元素构造数据上下文，由 `BrowseHierarchyActionBase.findBestHierarchyProvider` 在 `LanguageCallHierarchy` 中查找适用的语言提供器。提供器存在且 `getTarget` 返回元素，才进入符号构造。

* Java 字段和记录组件先保留。记录类也可返回自身。普通类尝试创建 `LightDefaultConstructor`。其余元素取最近的 `PsiMethod`，可包含自身。
* 轻量默认构造器复用类上的缓存。接口、记录、匿名或隐式类、类型参数、编译元素或编译文件均不创建。类需要有名字并且没有声明构造器。创建时沿用类的访问级别。
* `canonicalNamedElement` 优先保留已有可调用展示的具名元素，再尝试它的具名导航目标、具名元素本身，最后向上寻找最近的具名祖先，遇到文件为止。`isPresentableCallNode` 要求有效、不是文件、有所属文件、非空名字和非空显示名。
* `createCallSymbol` 在选根时要求可调用。它在长名和显示名中找第一个 `名称(`，以括号平衡计数取参数，直到右括号让计数归零。两处都拿不到参数就淘汰。因此字段可以消耗窗口，也可以是树中节点，单独查字段通常无法成为可调用根。

## Java 限定名提供器

`JavaQualifiedNameProvider.qualifiedNameToElement` 先找包，再从整个项目和库中找类。如果存在 `#`，取第一个 `#` 之前的类名，取其后至左括号之前的成员名。先查本类字段，再查本类同名方法，两处都不沿父类查找。没有参数串时第一个方法即可，有参数串时与参数类型的规范文本精确比较，类型之间用逗号和空格分隔。最终还有文件查找分支。`QualifiedNameProviderUtil` 同时是扩展点入口，其他提供器也可能接管查询。

反向生成限定名时，Java 类使用其规范限定名。Java 成员优先取 `类名#成员名`，匿名类使用已解析的基类，类没有限定名时退回成员名。仅在 `MethodSignatureUtil.hasOverloads` 为真时附加规范参数串。该格式也影响后续去重。`JavaQualifiedNameProvider.hasQualifiedName` 另外允许擦除类型后的参数串，用于 Java 贡献器的完整模式过滤，不能与以上直接查找混用。

## 名称、身份和精确匹配

`CallSymbol` 同时持有可读签名、展示名、歧义提示、文件路径、按插入顺序排列的名称集合和身份键。

* 显示名依次尝试使用视图的节点文字、长名、元素名，转成单行。若非空的单行长名与显示名不同，歧义列表显示为 `显示名 (长名)`。
* 构造可读签名时，优先从长名提取参数，其次从显示名提取。向上查最近能给出限定名的具名父节点。父名称已有 `.成员名` 后缀时沿用它，否则加上该后缀。因而 `link.Sub` 的构造器显示为 `link.Sub(String)`。没有合适父节点时还会尝试带 `.名称`、`#名称`、`::名称` 后缀的长名、元素本身的限定名和简单名。
* `stableQualifiedNames` 检查元素、为复制调整后的元素、不同的导航元素和它的调整结果。对有效元素依次尝试自身的限定名、`FqnUtil.getQualifiedNameFromProviders` 和 `QualifiedNameProviderUtil.getQualifiedName`。顶层元素还会尝试用文件包名拼接。`searchableNames` 接着加入非空的简单名、限定名、从父节点得到的名字及短写、显示名、长名和父节点派生的成员名称。
* `comparableNameVariants` 先加入单行原名，再加入把 `#` 换成点的写法，最后加入点分形式的最后两段及原始参数串。查找串不含左括号时，每一步还加入去参数形式。比较保持大小写和内部空白，参数中的点不作为所有者分隔符。`matchesPlainFqn` 只要请求的变体集合与可读签名或任意候选名称的变体集合相交即可。
* `identityKey` 取名称集合按序展开上述变体后的第一项。没有可用名称时用非空文件路径和签名连接。相同显示文字可能对应多个身份。相反，同一个方法通过不同查询途径进入时也只保留首次位置。

## 最终决策

在 `resolveTargetSymbol` 的偏移 357 比较名称。命中时在 366 进入优先列表。未命中且 `matchedInputPattern` 为真时在 385 进入备用列表。仅从短名得到、又无法通过名称比较的元素被淘汰。两个列表各自按 `identityKey` 保序去重，优先列表非空就完全舍弃备用列表。结果为零项时报告找不到可调用目标，多项时逐项给出歧义说明和 `symbolFqn`，恰好一项时创建调用层级。

下表为 Temurin 8u514、同一份 `Runner.java` 上记录的汇合结果。四个来源列分别是在偏移 226、336、491、655 或 810 看到的输入长度。最后两列是各自去重后的长度。

| 查询 | 限定名 | 完整模式 | 短模式 | 所有者或类型 | 优先 | 备用 |
|---|---:|---:|---:|---:|---:|---:|
| `link.Single(String)` | 1 | 5 | 263 | 0 | 0 | 1 |
| `link.Single.Single(String)` | 1 | 0 | 263 | 1 | 0 | 1 |
| `link.Sub.Sub(String)` | 1 | 0 | 461 | 3 | 0 | 3 |
| `link.Sub.Sub(java.lang.String)` | 2 | 0 | 461 | 3 | 1 | 2 |
| `link.Sub#Sub(String)` | 1 | 0 | 75 | 0 | 0 | 1 |

第一条的完整模式中有类、字段和方法。类有显式构造器，字段也没有可调用展示。唯一留下的备用项为 JDK 8 的 `jdk.internal.dynalink.beans.MaximallySpecific.getMaximallySpecificSingleDynamicMethods`，IDEA 实际把它选为根。第二条通过所有者扫描找到显式构造器。第三条给出三个歧义项，第四条选中字符串构造器，第五条选中无参构造器。

在另一个工程中，`dispatch.Catalog.Entry.getCode` 同时命中了 `dispatch.Catalog.Entry.getCode()` 和 `dispatch.RemoteCatalog.Entry.getCode()`。两个名称都产生 `Entry.getCode`。即使输入看似完整，比较时仍会生成短写。

### 工程 SDK 改变短名候选

同一个 [Queue.java](../../../tests/fixtures/jvm/Queue.java) 在 JDK 8 上查 `callbacks.Action.accept` 可直接展开。JDK 21 和 25 上，IDEA 同时列出工程方法 `callbacks.Action.accept(int)` 和 `javax.swing.Action.accept(Object)`。JDK 的 `ct.sym` 表明 Swing 从 Java 9 开始声明此方法。

JDK 21 的实机断点在四个来源分别记录了 1、1、358、0 个结果。两个方法都进入了优先列表。查 `callbacks.Action.accept(int)` 时四个来源变为 2、1、358、1，优先列表只剩工程方法。改为 `accept(Object)` 时优先列表只剩 Swing 方法。保留两项歧义输出，调用树本身用指定参数的查询另行验证。

## 局部同名方法先后不同的后果

[局部类样例](../../../tests/fixtures/navigation/reference/nesting/WidgetManager.java)有两个 `LumenWorker`，分别在第 17、29 行声明 `linkWorker()`。在 `search_symbol` 的位置映射处记录 PSI 对象编号和行号，再在 `resolveTargetSymbol` 的 BCI 366 记录同一个虚拟机内的对象编号。对象编号只用来关联本次事件。

`LumenWorker.linkWorker` 的前两步都得到零个目标，短名搜索得到五个，类型搜索无结果。两个局部方法都进入优先列表，`matchedInputPattern` 都为假，身份键都是 `linkWorker`，可读签名都是 `LumenWorker.linkWorker()`。`DefaultMethodNavigationContributor` 通过 `HashSet` 枚举，两个同名局部方法并没有稳定的源码行号次序。BCI 459 读键，468 把键放入集合，只有第一次插入才在 478 追加。备用列表有相同结构。

| 进入优先列表的顺序 | 去重后数量 | 下一层的路径 |
|---|---:|---|
| 29 行、17 行 | 1 | `nesting.WidgetManager.startWidget(int)` |
| 17 行、29 行 | 1 | `LumenWorker.visitWidget(String)` |

两种结果均已在同一构建实测。新进程的首个方法可能变化。校验保留第一次出现的 PSI，比固定某个子节点更能检出错误的去重阶段。`trace_checks.py` 用读到的对象编号和源码位置验证这条关系。原始重放仍报告任何树内容的不同。

## 实测边界与 Rust 实现

[名称变体](../../../crates/java/src/resolve/call_target/query/variants.rs)、[声明来源](../../../crates/java/src/resolve/call_target/query/providers.rs)和[符号身份](../../../crates/java/src/resolve/call_target/query/names.rs)分开处理。[增强模式](../../../crates/java/src/resolve/call_target/enhanced.rs)按声明和类型匹配，不参与严格模式的候选合并。以下为同一构建、JDK 8u514 下的原始事件。数量按进入该阶段的元素计数，目标列表保留首次出现位置。

| 场景 | 观测入口与结果 | 可执行断言 |
|---|---|---|
| 项目与同名依赖 | 八个 `WeaveCandidate` 中，`app.local.WeaveCandidate.weaveReceipt(int)` 的来源数量为 2、1、8、1。最后有 8 个身份，项目里的完整名称排在首位。把最后一个点改成 `#` 后第四步返回 0，仍有 8 个身份 | [四个同名类和不同源码附件](../../../crates/engine/tests/analysis/libraries/navigation.rs) |
| 短名耗尽 | `east.Label.text()` 的完整模式只找到 1 个方法，短模式的类模型交付 500 个类，停止时没有给符号模型留下名额。仅以 `Label.text` 查询时，两个项目方法已在完整模式命中 | [独立短名窗口](../../../crates/engine/tests/analysis/calls/candidates/sdk.rs) |
| 真实父方法 | `java.awt.List.add` 有 3 个优先结果。短模式保留 `java.util.List.add(int, E)`，排除重写 `Collection.add(E)` 的单参数方法。换用 `java.util.List.add` 有 4 个优先结果。仅有 `@Override` 注解不会产生父签名 | [方法贡献器](../../../crates/engine/tests/analysis/calls/candidates/contributors.rs) |
| 枚举常量 | `callbacks.Phase.accept(int)` 的完整模式没有结果，所有者扫描找到两个匿名方法，身份均为 `callbacks.Phase#accept`，只保留一个备用项。没有括号时不执行这次扫描 | [匿名类和枚举体](../../../crates/engine/tests/analysis/calls/anonymous.rs) |
| 编译嵌套类 | `fixture.Store.Channel()` 的所有者扫描返回嵌套类和构造器。精确命中 `Channel()`，备用方法 `channel()` 被舍弃。省略括号后只剩后者。两者路径都为外层 `Store.class` | [无源码的独立 JAR](../../../crates/engine/tests/analysis/calls/candidates/archives.rs) |
| 参数和局部变量 | `slots.Acceptor.inputValue()` 和 `slots.Acceptor.localDetail()` 都指向 `dispatch(String)`。去括号后没有根节点。字段 `sumValue()` 不会映射到方法 | [具名后代](../../../crates/engine/tests/analysis/calls/candidates/descendants.rs) |

复核路径使用 [JVM 指令清单](../../../tools/compat/navigation/reference/branches.tsv)。`JavaQualifiedNameProvider.getQualifiedName` 在 150 检查重载，159 获取规范参数。`MethodSignatureUtil.getOverloads` 在 45 压入假值，46 查询本类方法。`JavaCallHierarchyProvider.getElementForCallHierarchy` 在 1、8 区分字段和记录组件，40 尝试轻量构造器，54 取最近的可包含自身的方法。`PsiEnumConstantImpl.getInitializingClass` 在 6 读取初始化类子节点。`ClsClassImpl.getChildren` 在 66、77、88 依次取得字段、方法和内部类，`getOwnInnerClasses` 会跳过匿名类和局部类。

## Java 所有者的访问次数

`CallHierarchyAnalyzer.namedDescendants` 在偏移 37 比较 5,000 的上限，在 93 把匹配元素放入结果，在 154 返回。由 [Rust 观察器](../../../tools/compat/navigation/reference/rust/observe/record.rs) 记录命中时的计数及退出时的总数。根元素算第一次，第 5,000 个节点仍参与匹配。

`JavaStubPsiElement.getChildren` 遍历所有直接子节点。空白、关键字、空修饰符列表、空引用参数列表等也消耗次数。`JavaDocParser.parseCommentData` 在 74 判断换行，139 合并连续内容。标签有自己的值节点，`@see`、`@throws` 等还会引入引用节点。文档注释归属与[声明边界](search-symbol.md)一致。

[语法索引](../../../crates/syntax/src/java/visits.rs) 在解析 Java 源文件时按前序遍历语法树，根据 Java 产生式和间隔计算访问位置。只为超过窗口的单元保留声明和参数的偏移与序号。查询时用所有者起点计算相对位置。二进制类使用独立的内部类关系。普通限定名提供器和完整模型查询不消耗这个窗口。

[位置测试](../../../crates/syntax/tests/owner_visits.rs) 固定 161 种成员写法和 15 种类头。对类体模板 `class Cap { …void grab(int zebraProbe) {} }`，下表比较不同前缀的最后一次命中。每组增加一次重复后，实机和 [Rivo 调用测试](../../../crates/engine/tests/analysis/calls/candidates/descendants.rs) 都找不到参数，直接查询方法仍有效。

| 前缀中重复的内容 | 次数 | 参数位置 |
|---|---:|---:|
| `int vN;`，分号后无间隔 | 711 | 4,998 |
| `int vN;`，分号后一个空格 | 622 | 4,997 |
| `/** @since 1.0 */ int vN; ` | 262 | 4,999 |
| `/// cost` 加换行和 `int vN; ` | 383 | 5,000 |
| 单个字段前的单条文档注释里重复 ` * value` 加换行 | 1,655 | 4,999 |

## Java 类型的两种表示

`PsiFormatUtil.formatType` 在偏移 111 请求无注解的展示文本。`PsiClassReferenceType.getPresentableText(false)` 交给 `PsiNameHelper`，只取最后一段引用名和该段的类型参数。`PsiArrayType` 与 `PsiEllipsisType` 由最深组件类型和维数重建后缀。`PsiNameHelper.appendTypeArgs` 的 76 和 90 分别取完整类型、短类型。前者的泛型参数之间只加逗号，后者还加一个空格。方法的两个形参之间均使用逗号加空格。

[Rust 实现](../../../crates/java/src/resolve/call_target/type_text.rs) 保留通配符上下界、类型变量、数组及可变参数。源码中的注解和注释先按语法节点分离，注解的数组路径仍提供给检查器。严格模式把输入与生成的两种拼写逐一比较。[重载测试](../../../crates/engine/tests/analysis/calls/candidates/types.rs) 同时固定能唯一命中和仍有歧义的请求。以参数化内部类为例，`pads.Shape<java.util.List<java.lang.String>>.Cell<java.lang.Byte>` 和 `Cell<Byte>` 都能定位相同声明，`Shape<List<String>>.Cell<Byte>` 在这组重载中仍有歧义。

## 编译类与源码镜像

`ClsClassImpl.getChildren` 在偏移 18 至 57 取得类头的子节点，在 66、77、88 依次加入字段、方法、自有内部类。后者按类文件的 `InnerClasses` 顺序遍历。`getOwnInnerClasses` 的 77、160 会筛去匿名和局部类。`ClsEnumConstantImpl.getTypeElement` 直接返回空。`StubBuildingVisitor.visitMethod` 的 471 和 506 处理枚举构造器的名字与序号、非静态内部类的外部实例。底层调用边的描述符仍然包含这些参数。

`ClsTypeElementImpl.calculateChild` 在 4 判断原始类型，数组沿最深元素继续，引用类型构造引用节点。`ExternalTypeAnnotationContainer.forEnclosingClass` 在 30 为外部类生成路径。带路径的限定引用和引用列表里的类型参数要分开计数。`ClsParsingUtil.getMemberValue` 在 63 为数组注解值生成子树。单纯统计声明数量会漏掉这些子节点。

`ClsMethodImpl.calcSourceMirrorMethod` 的 7、21、48 先找源码类和同名声明，再比较签名。`MethodSignatureUtil.areParametersErasureEqual` 先比较参数个数，再检查擦除类型，`calcErasedParameterTypes` 在 65 调用 `TypeConversionUtil.erasure`。源码附件提供导航位置，方法体和文档不占用编译类的访问名额。

[Rust 遍历](../../../crates/classpath/src/classfile/owner.rs)按这个顺序记录可见的方法和形参，再按[签名关联源码](../../../crates/classpath/src/calls/selection/compiled.rs)。在 Temurin 8u514 的编译类里，`Formatter` 的 `DateTime` 在第 501 个位置，`HashMap` 的 `TreeNode` 在第 997 个位置，`Pattern` 的 `Node` 在第 4,380 个位置。三者的访问总数分别为 2,155、2,547 和 4,517。直接扫描源码的窗口会受到前面方法体长度的影响。按[采集步骤](verification.md)比对了 32 个 JDK 8 类，59,992 个位置的节点类型和先后次序完全相同。这个结果只衡量遍历，最终响应还取决于候选、排序、源码绑定和调用树。

## 已知限制

位置计数尚未逐项覆盖所有 Java 产生式、语法错误恢复和复杂文档标签。其他编译器生成的二进制声明、复杂注解和其他语言的遍历上限仍需独立回放。次序不稳定的同名方法、缺失或不一致的源码镜像也会影响结果。这些验证不覆盖所有语言提供器和调用树边。
