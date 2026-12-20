# Java 调用层级如何产生子节点

沿[工具层](calls-entry.md)的 createHierarchy 和 hierarchyChildren 进入 JavaPlugin.xml 声明的 JavaCallHierarchyProvider。下文对应 IU-263.8311.190，分支取自 REA 归档、反编译方法体和 JVM 指令。调用方向影响搜索对象、构造器、递归以及次数。

## 从目标到当前成员

JavaCallHierarchyProvider.getTarget 要求 DataContext 存在项目。字段和记录组件直接保留。record 类保留类本身，其他类尝试 LightDefaultConstructor.create。没有产生目标时从原元素自身开始向上找 PsiMethod。提供器接受某个元素后，MCP 选根仍有可调用展示检查。

* LightDefaultConstructor.create 先取类上的 DEFAULT_CONSTRUCTOR 用户数据。未命中时排除接口、record、匿名类、隐式类、类型参数、编译元素和编译文件中的类。只有类名非空且没有构造器才创建非物理方法，复制类的访问级别，包装为 LightDefaultConstructor 并存回类对象。已有显式无参构造器不走合成分支。
* CallHierarchyBrowser.createHierarchyTreeStructure 根据类型和当前范围分别创建 CallerMethodsTreeStructure、CalleeMethodsTreeStructure。两者创建的基础描述符父节点为空，目标为传入的 PsiMember。层级描述符的目标、归属成员、文件和引用不是同一份数据。
* CallHierarchyNodeDescriptor.getEnclosingElement 对 record 类调用 JavaPsiRecordUtil.findCanonicalConstructor。按构造器数组取第一个紧凑构造器，或第一个与记录组件数量一致、逐个类型擦除相等的构造器，比较前把两侧可变参数都转为数组。未命中返回空。普通元素从自身开始取最近的记录组件、字段、方法或类。isValid 依赖能否得到该成员。
* getPresentation 优先使用 JavaTemplatePresentationSupport 各扩展第一个非空 hierarchyName。随后方法走 PsiFormatUtil.formatMethod，替换器为空，格式参数 257、2。字段和记录组件取名称，类取 ClassPresentationUtil 的简单名。MCP 使用不带界面属性的 presentation。update 为界面追加的位置和计数不能直接用作该字符串。
* 工具请求安装的范围为 All。HierarchyTreeStructure.getSearchScope 先取项目 allScope，对其余非预置分支查同名 NamedScope，存在才改成过滤范围。基础元素属于暂存文件时另并入文件范围。isInScope 对 All 直接返回真。搜索执行器还会与方法的 useScope 相交。

## 出向树

CalleeMethodsTreeStructure.buildChildren 从根描述符取基础元素。根是方法时使用其所属类，否则使用目标本身。当前节点使用自己的归属成员。

| JVM 位置 | 条件与数据 |
|---|---|
| 70 | 当前是 LightDefaultConstructor 时只找父类无参构造器。存在且在范围内返回一个描述符，否则空。其余非方法或 SyntheticElement 直接返回空 |
| 194 | 有方法体才调用 collectCallees。遍历子元素时先递归下钻，再处理子元素本身。递归 46 后的 75、128、183 分别解析方法表达式、new 的构造器和方法引用。普通调用保存方法引用表达式，new 保存类或匿名类引用，方法引用保存自身。未解析项不加入。此处没有按 lambda 或局部类边界提前停止递归 |
| 209、217 | 构造器没有显式 this 或 super 调用时追加父类无参构造器，引用为空。JavaPsiConstructorUtil 遍历方法体中的调用，要求名称 token 为 this 或 super 且最近所属方法为当前构造器，首个命中即停。包含无方法体的空结果一起按 PSI 修改计数缓存 |
| 269、281 | 依次连接上面收集的列表和 OverridingMethodsSearch.search(method, scope, true).findAll()。覆写项没有引用。即使没有方法体，非合成方法仍会进入后续搜索 |
| 357、430、448 | 范围外和 isRecursiveNode 返回真的项跳过。按 PsiMethod 建表，第一次建立描述符并按出现次序放入结果。再次出现时递增内部次数。只有引用非空才追加到 references，工具层最终用列表长度或 1 |

findNoArgSuperConstructor 要求所属类和父类存在。父类没有构造器时再尝试合成默认构造器，否则按声明序取首个参数列表为空的方法。出向这一步没有接收单个可变参数的特殊分支。

## 入向树

CallerMethodsTreeStructure.buildChildren 在 12 取得归属成员。无成员、无根描述符、无基础成员、无原始所属类分别有空结果分支。局部类和匿名类按 qualifiedName 为空识别。若方法所在类的父为 new 表达式且再上一级为参数列表，先改用参数列表归属成员。调整后若所属类仍为匿名类，用其父类作为预期限界。当前成员自身是匿名类时改取其父元素的归属成员。244 用根成员所属类计算搜索范围，288 用当前归属类创建原始类型。

1. 对方法建立 HashSet，加入当前方法及 331 找到的最深父方法。每个方法在 411 单独调 MethodReferencesSearch.search，strictSignatureSearch 为真。遍历顺序来自集合，不能假设当前方法一定先到达。
2. 引用处理 lambda 先排除 JavaDoc 内部引用。27 对 PsiQualifiedReference 取限定符，仅表达式类型可经 resolveClassInClassTypeOnly 得到接收类。取不到时 65 解析引用，若解析到方法则取其所属类。如果接收类和预期限界均已知，101 要求二者在任一方向同类或存在深继承关系。接收类是类型参数时另遍历其所有父类。仍无法确定类型时继续交给处理器。
3. 148 按 hierarchy.referenceProcessor 扩展顺序调用，某一处理器返回 false 就停止处理本条引用，外层搜索仍继续。处理表在同一当前节点的各个被查方法之间共享。每个被查方法处理完后 468 再向 hierarchy.elementProvider 请求补充成员。computeIfAbsent 按成员建描述符，已有项不会替换。最终取 HashMap.values。
4. 字段与记录组件走 568 的 ReferencesSearch.search，改取各引用的宿主元素。642 合并补充成员，先按元素 distinct，再以根描述符作为父构造节点，过滤无归属成员的结果。这条路径不通过上面的方法引用 lambda。
5. intellij.lombok.xml 的 LombokFieldHierarchyElementProvider 要求字段或构造器，且模块有 Lombok 类。字段查本类中导航回该字段或声明关联的 LombokLightMethodBuilder，再查直接内部类中关联的方法。构造器只查内部类的关联方法。其他成员直接空。

### Java 引用处理器

JavaCallReferenceProcessor.process 中，method 是当前方法，methodToFind 是这一轮搜索的方法，两者可能不同。这个区别控制限定符源类型的检查。

* PsiReferenceExpression 的 super 限定符类型无法解析，或原始类深继承该 super 类时停止。对于存在限定符的非静态搜索，限定符类型为 PsiClassType、不能从原始类型赋值且两个方法对象不同时，在限定符类查同签名方法并允许查父类。若找到的方法不在待查集合里则停止。
* 其他引用必须能作为 PSI 元素处理。new 表达式只接受自身 classReference，匿名类只接受 baseClassReference，其他情况只有 LightMemberReference 进入。非 PSI 和无关引用可交给下一处理器。
* 宿主为类时尝试合成默认构造器。323 用 CallHierarchyNodeDescriptor.getEnclosingElement 得到聚合键，341 检查递归。在共享表的同步块里，首次出现创建可导航到引用的描述符，已有项在 409 检查是否含该引用，只有未包含时才在 417 增加内部次数。**423 的 addReference 在两个分支会合之后执行。** 重复引用可以再次进入列表，不能把内部使用次数当成 MCP 的次数。
* isRecursiveNode 在 19 先向父走一步，在 41 找祖先 PSI 最近的字段、方法或类，在 47 用对象身份比较。入向传当前方法，出向传候选被调用方法。直接自调用第一次可见。入向的检查位于 Java 引用处理器内部，字段、补充成员等其他路径还要分别核对。

## 入向搜索的匹配单位

PsiSuperMethodImplUtil.canHaveSuperMethod 在此调用中排除构造器、静态与私有方法、没有所属类的元素和 Object 自身声明。DeepestSuperMethodsSearch 的 MethodDeepestSuperSearcher 把起始方法提前加入结果去重集合，递归调用 findSuperMethods，有单独的防环集合，只提交没有更上层方法且首次出现的项。MethodSuperSearcher 读 HierarchicalMethodSignature，要求 isSubsignature、静态性匹配并可从当前方法访问。当前父签名不可用时继续上溯。起始方法由调用树另外加入。

每一次 MethodReferencesSearch.search 都有自己的 SearchParameters。方法无效时 effectiveSearchScope 为空，否则缓存请求范围与 PsiSearchHelper.getUseScope(method) 的交集。未传共享优化器时新建 SearchSession、SearchRequestCollector，把扩展查询和 SearchRequestQuery 按序合并，再用 UniqueResultsQuery 去重。共享优化器分支只包装扩展查询。ReferenceDescriptor.MAPPER 取引用宿主的虚拟文件，将宿主范围起始偏移与引用内部偏移相加，宿主无范围时以零为基数。相等只比文件和偏移。此去重只覆盖单次查询。

### JavaIndexingPlugin.xml 的 MethodUsagesSearcher

1. 在 smart 读操作取得方法所属类、构造器标志、名称和是否为无参的注解 value 方法。无所属类或有效范围为空时退出。构造器先进入 ConstructorReferencesSearchHelper，注解 value 另查注解类引用并处理省略的默认属性，之后仍有通用搜索。
2. 严格签名且所在类匿名或 final，或严格签名且方法为 static、final、private 时，直接对方法做 ReferencesSearch.searchOptimized。其余情况下，名称非空则按词登记请求。严格模式只登记当前方法，宽模式枚举该类直接声明的同名方法。
3. 每个方法用其可用范围与有效范围取交，区分大小写，searchContext 为 11。UsageSearchContext 中这包括代码 1、注释 2、外语片段 8。这里未加字符串 4。方法可用范围的并集限制属性搜索。SimpleAccessorReferenceSearcher 对可推导属性名再与方法 useScope、自定义属性范围提供器并集取交，按标志 8 搜索。
4. MethodTextOccurrenceProcessor 按方法和词在元素内的偏移构造 PsiReferenceService.Hints，再用 ReferenceRange 过滤。忽略失效方法和明确不能解析到方法的 ResolvingHint。引用直接 isReferenceTo 命中交给消费者，否则调用 resolve 并进入 processInexactReference。已解析非静态方法可通过所属类间的替换器和 isSubsignature 命中父方法。仅宽松模式还允许同等所属类。严格签名不会关闭继承路径。

### 构造器引用

* 全局范围先与 JavaFilesSearchScopeProvider 范围相交，局部范围沿用。查所属类引用，匿名类的父节点再上移一层，new 表达式必须成功解析构造器，严格模式按 PsiManager.areElementsEquivalent 核实。枚举常量另按范围和 isReferenceTo 检查。语言级别至少 8 还检查引用名为关键字的构造器方法引用。
* 在本类查 this，直接子类查 super，子类先取导航元素。跳过合成方法和严格模式下的目标方法自身。显式调用要通过范围检查、关键字和解析目标。若没有显式委托，无参或唯一参数为可变参数才可能隐式调用。子类无构造器时使用类作为候选，有构造器时分别考察处在范围内的方法。
* processImplicitConstructorCall 排除匿名类和非直接父类。JavaResolveUtil.resolveImaginarySuperCallInThisPlace 创建空实参列表，挂入以上下文为当前使用位置的临时文件，在父类类型上执行构造器解析。只有与目标等价才创建 LightMemberReference。可用名称标识符时取标识符在父元素内的起点和长度，负起点产生特殊负范围。这里需要真实的重载决议，单纯判断存在无参方法不够。

## 出向覆写方法的来源

OverridingMethodsSearch.search 先调用 PsiUtil.canBeOverridden。无所属类、构造器、static、final、private 方法，匿名或 final 所属类返回空查询。其余用唯一结果查询分派。JavaOverridingMethodsSearcher 的入口分两条。

* 全部文件都是 Java 的局部范围，逐文件进入读操作递归访问类，要求深继承后调用 findOverridingMethod。消费者返回 false 时停止遍历。其余范围进入通用分支。
* 通用分支先按被查 PsiMethod 取 HighlightingCaches.OVERRIDING_METHODS。未命中时在整个工程的 allScope 并行查继承类，启用深度、继承核对和匿名类，枚举要求语言相同。每次读操作取可用覆写，放入同步保护的 HashSet。只把物理方法写回弱键软值表。收到 ANY_PSI_CHANGE_TOPIC 的物理 beforePsiChanged 时清空。复用该全集时逐项查取消并按本次搜索范围过滤。工具传入 checkDeep 为真。
* findOverridingMethod 首先看继承类本身的同名方法，把父方法签名按该类替换，找第一个满足 isSubsignature 的方法。排除静态候选。若父方法包可见，比较父类与被查继承类是否同包。父声明属于接口、继承者是普通类、其父类没有实现该接口但有同名方法时，另按派生类上的签名查父类的方法并套用相同可用性检查。不能只枚举直接覆写声明。

## 对照位置和限制

[派发](../../../crates/java/src/resolve/dispatch.rs)按方向和种类进入[虚调用者](../../../crates/java/src/resolve/dispatch/incoming.rs)、[引用位置](../../../crates/java/src/resolve/usages.rs)与[构造委托](../../../crates/java/src/resolve/constructors.rs)。[遍历](../../../crates/java/src/resolve/hierarchy/traversal.rs)在整个入向节点范围检查祖先键，出向对候选过滤，另由[依赖库](../../../crates/classpath/src/calls/mod.rs)加入外部来源。这里要分别比较 PSI 对象、导航后声明、原始引用位置、所属节点以及显示签名。一个键无法替代这五种判断。特别是构造器两向的参数筛选、引用列表与显示计数、补充成员和覆写合并点。

同构建中还存在 Groovy、Kotlin 的引用处理器。方法和普通引用、覆写、父方法、最深父方法五个搜索扩展点合计 78 条静态声明、77 个实现类。只计 XML 声明。Java 主路径之外的适用条件、索引如何生成候选词和文件列表、合成成员的身份、Java 类型推断与签名替换需要继续沿实现核对，不能从声明数量推断实际参与的查询。
