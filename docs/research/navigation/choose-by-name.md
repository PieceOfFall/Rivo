# 两个模型怎样交付候选

本页记录 `DefaultChooseByNameItemProvider` 在无头 MCP 中的实际调用路径。两个调用方复用了提供器，参数和消费方式分别见[符号搜索](search-symbol.md)和[调用目标](call-target.md)。这里的“名称”指索引返回的字符串，“元素”指取得的导航对象。同一个名称可来自多个索引，也可以对应多个文件中的元素。

## 准备查询

| 量 | 决定它的代码 | 本构建中的值或规则 |
|---|---|---|
| 模型 | MCP 构造的视图 | 类优先，符号随后。只找类型时省去符号模型 |
| 作用域 | `FindSymbolParameters` | 搜索由路径和外部开关决定。调用目标查找包含库 |
| 视图上下文 | `DefaultChooseByNameItemProvider` | 实测为空，不存在当前编辑文件 |
| 分隔符 | `getSeparators` | 类模型观测到 `$` 和 `.`，符号模型观测到 `#`、`$` 和 `.`。来自模型和贡献器 |
| 模型标记 | `McpChooseByNameViewModel.transformPattern` | 调用模型的 `removeModelSpecificMarkup`，类模型每次去掉一个开头的 `@`，符号模型在此处原样保留 |
| 搜索位置 | `isSearchInAnyPlace` | 为真。`canShowListForEmptyPattern` 为假 |

1. MCP 先用视图转换一次输入，结果作为完整模式。`computeChooseByNameLocalPattern` 在完整模式上对每种分隔符分别取最后出现位置。如果位置恰为串长减一，就对该种分隔符向前再查一次。取所有有效位置加相应分隔符长度的最大值，至少为零。由此处截到结尾作为局部模式。末尾的分隔符可能被保留。
2. `getSortedNamesForAllWildcards` 重新构造两个用于名称查找的模式。完整形式经 `buildQualifiedNamePattern` 执行视图转换和移除模型标记。短名形式由 `buildNamePattern` 在视图转换后再按上面的位置规则截取。两者分别经 `convertToMatchingPattern` 再移除模型标记。保留这些调用次数才能解释重复的 `@` 和末尾分隔符。
3. 装饰规则使用 Java `String.trim()` 后的 UTF-16 长度判断，长度大于 1 才在**未经修剪的内容**前加 `*`。即使内容已有星号也可再加一个。偏爱起点的开关则看完整模式是否以 `*` 开头。未以星号开头才启用。装饰后的完整形式为空时返回空列表。
4. 进入处理元素阶段还会单独构造完整名称匹配器。它处理跨分隔符的匹配，与本节按短名称枚举的匹配器用途不同。

## 从字符串到名称列表

`getAllNames` 调用 `ChooseByNameModelEx.processNames`。对每个名称先试装饰后的完整形式，仅在两种形式不同且完整形式存在时执行。完整匹配成功立即采用该分数。否则试装饰后的短名形式。若模型提供别名扩展且原名未匹配，会依次重试别名，保留原名用于查元素。平台有自定义产品匹配器和自定义模型入口，本构建的 Java 路径使用[名称匹配器](matcher.md)。

每轮先收集，之后排序。排序逐项比较下列条件，前项得出先后时不看后项。

1. 名称与未装饰的完整模式按 `equalsIgnoreCase` 相等者优先。
2. 名称与该轮的比较模式按 `equalsIgnoreCase` 相等者优先。首轮使用装饰后的完整形式，追加轮使用装饰后的后缀。
3. `MatchResult.matchingDegree` 大的优先。
4. `String.compareToIgnoreCase` 升序。大小写不同仍可能相等。此处没有再按文件名、行号或大小写二次排序。

首轮收集不以名称去重。若完整模式有内嵌星号，按从左到右的位置追加查找。遍历区间是去掉平台装饰的限定模式索引 1 至长度减 2。每遇一个 `*` 就取其后的**完整后缀**，施加相同装饰，再单独匹配和排序。初始化一个包含首轮所有名称的集合，只在新名称首次进入该集合时追加到列表末尾。各轮之间不按分数重排。首字符和最后一个字符不会单独启动追加轮。

## 名称来源与二次查找

`ContributorsBasedGotoByModel` 先排除当前索引状态不可用的贡献器。名称枚举可以并发，结果通过同步收集器汇合。此构建实机观测到类模型 6 种、符号模型 28 种贡献器，合起来 32 种运行时类。不同语言可共用一个名称。相同项目在其他安装环境的扩展点列表可能不同。

* 每次 `processContributorNames` 为一个贡献器新建 `IntOpenHashSet`。只有名称处理器接受后，才把该字符串的 Java `hashCode` 放进集合。结束时在 BCI 60 用它替换该贡献器上一次的集合。因此追加轮会改变后续可取的元素，首轮排过序的名称列表仍保留。
* `getElementsByName` 逐名检查贡献器，在 BCI 97 和 100 计算并查找哈希。缺少过滤集合或集合内有该哈希时才参与。两个不同的名称可能具有相同的 32 位值。这里只筛选要查询的贡献器，查元素时仍传原始名称。
* 可用贡献器经 `JobLauncher` 并发查找，结果写入同步列表。支持 `processElementsWithName` 的贡献器直接收到完整参数，再由模型执行 `acceptItem`。旧接口返回的项目会额外检查文件是否在作用域中。文件存在与否、过滤器允许的语言和当前索引状态均可能影响结果。

## Java 索引和过滤

`DefaultClassNavigationContributor` 使用排除了指定语言的 `PsiShortNamesCache`。`CompositeShortNamesCache` 再分派给具体缓存。Java 的 `PsiShortNamesCacheImpl` 经短类名、方法、字段等不同 stub 索引工作。`StubIndexEx.processAllKeys` 枚举名称与 `processElements` 查实际元素是两个步骤。查元素时 `JavaSourceFilterScope` 还要检查基础范围、项目索引、源码根、库类根和是否强制搜索库源码。枚举阶段出现一个名称不能证明对应元素可见。

* 类模型要求可打开且物理存在的类，符号模型中的 `ForSymbolNavigationContributor` 允许非物理类。可打开的 Java 成员必须有所属文件和虚拟文件。若参数中的局部模式仍以 `@` 开头，要求注解类型。前面已发生的模型标记处理会改变这一条件。
* 使用完整模式里最后一个点之后的内容检查内部类。含 `$` 时先尝试 `ChooseByNamePopup.patternToDetectAnonymousClasses`，成功时取第一捕获组。仍含 `$` 才要求存在外层类，并用前置星号匹配 JVM 类名的短名。
* 字段贡献器能收到字段和记录组件。方法贡献器跳过构造器，检查可打开性和限定名谓词，先收集到 `HashSet<PsiMethod>`。收集成功后再逐项处理重写关系。显式构造器另有[调用目标恢复流程](call-target.md)。
* `getQualifiedNameMatcher` 在完整模式含 `#` 且以 `)` 结束时使用 `JavaQualifiedNameProvider.hasQualifiedName`，可比较规范类型和擦除后的签名。模式不含点、井号或美元符时直接通过。其余情况按顺序把 `#`、`.`、`$` 分别替换为 `.*`，再在开头追加星号。第一次替换产生的点会参加第二次替换，故一个井号得到 `.**`。用它匹配 `PsiUtil.getMemberQualifiedName`。
* `hasSuperMethod` 只在可能重写时查父签名。模式含字面点且 `ide.goto.symbol.include.overrides.on.qualified.patterns` 开启、项目索引暂不可用、成员为私有或静态、找不到所属类时跳过过滤。否则检查层次签名的父签名，有一个父方法同时在作用域中并通过相同限定名谓词就排除当前方法。实际请求触发过 BCI 19 和 BCI 109 两个不同的出口。是否写有 `@Override` 注解不决定这一结果。

### 一个能区分各轮和各贡献器的例子

Temurin 8u514 编译的 `hash.Host` 测试包中，每组都有一个类、一个字段和一个普通方法使用同一个名字。左列是三者的名字，第二列是另一个以 `Z` 开头的 Java 标识符。两列在同一行具有相同的 Java 字符串哈希。五组放在同一个工程，用不同哈希隔离。每条请求先查左列名字，把末尾的 `Zip` 换成 `*Z`。这里用集合说明命中类别，另行记录返回顺序。

| 主名称 | 同哈希的名称 | 第二列实际声明 | 以 `*Z` 结尾的请求返回 |
|---|---|---|---|
| `VectorPlane0Zip` | `Zed0BRQQCES` | 无 | 空 |
| `VectorPlane1Zip` | `Zed0BRQRCES` | 方法 | 只有原方法 |
| `VectorPlane2Zip` | `Zed0BRQSCES` | 字段 | 只有原字段 |
| `VectorPlane3Zip` | `Zed0BRQTCES` | 类 | 只有原类 |
| `VectorPlane4Zip` | `Zed0BRQUCES` | 类、字段和方法 | 三者都有 |

首轮能匹配主名称，追加轮只有单个 `Z`，没有前置星号装饰。该轮筛掉主名称。同哈希的其他声明能使对应贡献器通过查询前的过滤，最终仍按主名称取元素。直接用主名称查询时每组都返回三项。对照组使用 `VectorPlane*Zi` 时，后缀长度变为 2，平台加上星号，五组共返回 15 项。

## 元素的完整名称与精确后缀

* `GotoClassModel2.getFullName` 排除无效 PSI，尝试各 `GotoClassContributor` 的限定名，最末尝试简单名。Java 类贡献器优先返回类的限定名，缺失时以容器展示加点和类名构成。
* `GotoSymbolModel2.getFullName` 也先尝试类贡献器，之后取元素名称。元素或导航包装能提供 PSI 时，用 `SymbolPresentationUtil.getSymbolContainerText` 的结果加点和名称。英文环境中实测的 Java 方法全名含有 `of ` 前缀，例如 `of survey.Ticket.verifyOrderReceipt`。这不同于 Java 贡献器预筛时使用的成员限定名。没有 PSI 时只用元素名。
* `buildFullPattern` 对完整模式和视图转换后的完整模式分别处理，移除模型标记，加前置星号，将模型分隔符逐个换成“星号、U+0000、星号”。无定制工厂时用 `NameUtil.buildMatcherWithFallback`，原模式优先，转换后的模式备用。候选全名的分隔符统一替换成一个 U+0000。`matchQualifiedName` 匹配失败就淘汰。`search.everywhere.fuzzy.class.search.enabled` 默认关闭。若开启，失败时另有路径编辑距离回退，阈值为 0.7。默认无头环境的规则不启用这一项。
* `search.everywhere.qualified.symbols.exact.match.priority` 默认开启。精确标记要求去除原串左括号以后内容所得的末段与转换后的末段相同。去掉尾部空白后，模式须非空、不含星号且至少含一种分隔符。分隔符统一成 U+0000。完整名称以该串**大小写完全相同**的形式结束，且左侧是字符串开头、U+0000 或非 Java 标识符组成字符，才是精确后缀。
* `processByNames` 对同一个名称下的多个元素才分组排序。精确后缀优先，其次元素比较器，再按完整名称匹配的 `MatchResult` 比较。单元素也要通过完整名称匹配。送出的描述符权重使用名称分数，精确者额外加 5,000。MCP 按提供器的交付顺序消费，没有再按该权重全局排序。

八份同名的 `WeaveCandidate` 声明中，`@WeaveCandidate` 可查到八个非注解类，`@@WeaveCandidate` 返回空。`WeaveCandidate#weaveReceipt` 与 `WeaveCandidate$weaveReceipt` 各命中八个方法，`app.local.WeaveCandidate#weaveReceipt(int)` 在 `search_symbol` 中返回空。不能把调用树的参数签名解析套用到此处。

## 同名元素的次序

`PathProximityComparator.compare` 在 BCI 6 调用 `PsiProximityComparator.compare`。优先选择 PSI 或能解包到 PSI 的导航项。上下文为空时跳过使用统计。此处实际调用 `getProximity(PsiElement, PsiElement)`，它即使没有上下文也会创建权重对象。另一个接收 `Computable` 和 `ProcessingContext` 的重载有不同的空值条件。

`WeighingComparable.compareTo` 按运行时注册顺序惰性计算各项。非空项优于空项，非空值按其自然顺序取较大者。BCI 77 表示只有一侧为空，99 表示首个不相等的值，106 表示整组相等并复用已算的权重。比较时对返回值取负数。下表是实际跟踪的 15 项，序号从零开始。空上下文下的值限定在本次观测的 Java PSI，定制插件可能改变顺序和返回值。

| 序号 | 权重类 | 无头 Java 路径 |
|---:|---|---|
| 0 | `AccessibilityWeigher` | 通常为 `NORMAL`。包名以 `com.sun.`、`sun.`、`org.omg.` 开头的类以及 `java.awt.List` 为 `DISCOURAGED`。这个条件只应用于类 |
| 1 | `ReferenceListWeigher` | `unknown` |
| 2 | `SamePsiMemberWeigher` | 空 |
| 3 | `ExplicitlyImportedWeigher` | `UNKNOWN` |
| 4 | `JavaInheritanceWeigher` | 假 |
| 5 | `GrReferenceListWeigher` | `unknown` |
| 6 | `OpenedInEditorWeigher` | 空 |
| 7 | `SameDirectoryWeigher` | 真 |
| 8 | `SameSourceRootWeigher` | 空 |
| 9 | `SameModuleWeigher` | 比较模块引用。两者均为空得 2，元素有模块而位置为空得 1 |
| 10 | `PreferKotlinxLibrariesWeigher` | 无 Kotlin 位置，空 |
| 11 | `KnownElementWeigher` | 0 |
| 12 | `InResolveScopeWeigher` | 假 |
| 13 | `DirectoryTypeWeigher` | 0 |
| 14 | `SdkOrLibraryWeigher` | 空 |

`ProximityLocation.getProject` 从位置取项目。位置为空时，即使 MCP 请求有项目，这里的项目仍为空。`ModuleUtilCore.findModuleForPsiElement` 处理成员时从所属文件逐层找宿主，检查文件、原文件上的模块标记和 `ModuleContext`，最后从原文件的虚拟文件查询项目文件索引。无头位置没有模块，因此取不到所属模块的库成员在第 9 项可能优于项目成员。对文件系统项另有按 SDK、库和引用模块查找的分支。

只有上表没有分出顺序时，才在 BCI 17 和 31 检查编译元素的导航目标是否仍为自身。此类元素排后。再相同时按完整名称分数降序，然后按归一化全名忽略大小写升序。仍相等时保留输入顺序。方法的 `HashSet`、文件索引、扩展点并发和 JVM 对象身份均可能影响这种平局，基线要区分稳定顺序和同分顺序。

### 相同源码布局的交叉检查

在一个 Java 8 工程中放入八个不同包下的 `WeaveCandidate`，其中两份为工程源码，三份为带匹配源码附件的库，三份为纯二进制库。每个类都声明 `weaveReceipt(int)`、`weaveMarker()` 和字段 `weaveAnswer`。开启 `include_external` 时，同名组实机顺序如下。

| 次序 | 查类 | 查方法或字段 |
|---:|---|---|
| 1 | `javafx.paint` | `com.sun.example` |
| 2 | `zipped.read` | `javafx.paint` |
| 3 | `data.binary` | `zipped.read` |
| 4 | `app.local` | `data.binary` |
| 5 | `org.omega` | `org.omg.demo` |
| 6 | `com.sun.example` | `sun.companion` |
| 7 | `org.omg.demo` | `app.local` |
| 8 | `sun.companion` | `org.omega` |

类先按第 0 项分层，普通类中再按第 9 项和能否跳到源码分层。成员没有上述类包名降权。只查项目时两种查询都只返回工程内的 `app.local` 和 `org.omega`。`analyze_calls` 查短名时八个同名方法都能进入歧义列表。

## 有无 SDK 时的父方法

`DefaultMethodNavigationContributor.hasSuperMethodCandidates` 偏移 3、14 和 25 检查私有、静态和所属类。`hasSuperMethod` 的 44、49 读取层次签名及其父签名，91 和 100 分别判断范围和限定名。仅在本轮模式含字面点且启用对应注册项时，从 19 提前返回。完整模式和短模式分别判断。

1. `PsiSuperMethodImplUtil.buildMethodHierarchy` 在 282 调用 `PsiClassImplUtil.getScopeCorrectedSuperTypes`。366 和 416 处理泛型替换及递归。继承签名经 `putInMap`、`solveMergeSuperType` 和 `mergeSupers` 合并。后者在 170、186 加入父签名。子签名检查位于 `solveMergeSuperType` 的 77。
2. `ScopedClassHierarchy.calcImmediateSupersWithCapturing` 在 19 取直接父类型。经类型修正、通配符捕获和泛型解析后，在 111 检查范围。列表为空且有显式继承时，在 170 尝试解析 `java.lang.Object`。解析不到该类时不能凭空加入它的方法。
3. `PsiClassImplUtil.getSuperTypes` 在 101、108 读取继承和实现列表。没有显式继承时，163 至 207 排除根类自身并插入 `Object`。实现接口的普通类和不继承其他接口的接口也受这个分支影响。`ClsClassImpl.getSuperTypes` 在 26 调用同一实现。

[进程测试](../../../tests/stdio/sdk_calls/parents.rs)在六个包里各声明一个同名类型，覆盖普通类、项目内父类、仅实现接口、接口、继承接口和显式继承根类。项目内检索 `toString` 看到全部六个声明。包含 SDK 时，父方法也在范围内，短模式排除六个重写。限定模式 `ProbeNode.toString` 保留六个。`ProbeNode#toString` 的父方法不匹配限定名，也保留六个。取出 SDK 后，外部范围搜索 `java.lang.Object` 返回零项，六个声明重新出现。

在同一个 JDK 8 工程中，`slot0.ProbeNode.equals(Object)` 只有一个调用目标，`slot0.ProbeNode.equals(ProbeNode)` 则有六个，省略参数时有七个。实机的 `java.net.URI.toString()` 与 `java.net.URI.getHost()` 也走不同分支，前者唯一，后者仍有歧义。根类同名方法的其他重载不可一并删除。
