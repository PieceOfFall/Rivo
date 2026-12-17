# Java 引用怎样进入调用树

入口是 `CallerMethodsTreeStructure.buildChildren`。本页补充[调用树](call-tree.md)里 Java 引用处理的细节。以下正反例都在[同一份 Java 8 源码](../../../tests/fixtures/navigation/reference/lineage/ConstructorGraph.java)中。逐条期望值见 [lineage.py](../../../tools/compat/navigation/reference/lineage.py)。

## 方法引用检索

1. 取当前方法及其最深层的父方法，保存为集合。每个方法单独执行严格签名模式的 `MethodReferencesSearch`，使用同一个描述符表。字段、记录组件的搜索另外处理。
2. `MethodUsagesSearcher.processQuery` 读取方法所属类和有效作用域。找不到类或作用域为空时退出。构造器另走下文的专门搜索。无参的注解成员 `value` 还会从注解类引用中寻找仅含一个未命名参数的用法。
3. 要求严格签名，且所属类匿名或为 `final`，或者方法是 `static`、`final` 或 `private` 时，使用 `ReferencesSearch.searchOptimized`。其余有名字的方法按方法使用范围与搜索范围取交集，按原大小写搜词，当前分支的搜索上下文掩码是 11。严格查询只取该方法，非严格查询可展开同名声明。
4. `MethodTextOccurrenceProcessor` 请求当前偏移的引用，检查偏移是否在引用区域内。跳过无效方法与明确不能指向方法的解析提示。`isReferenceTo` 命中时直接消费。否则解析引用，对非静态的实际方法计算类之间的类型代换，用代换后的目标签名和实际签名做 `isSubsignature` 判断。只有非严格查询才继续接受同一所属类的其他重载。简单属性名的附加查找还会取 `CustomPropertyScopeProvider` 的作用域并集和方法使用范围的交集。
5. `CallerMethodsTreeStructure.lambda$buildChildren$0` 首先剔除 Javadoc。显式接收者优先用限定表达式的类型，取不到时才使用解析到的方法声明类。预期类与实际类都已知时，执行 `areClassesRelated`。BCI 27 表示直接通过，73 表示由类型参数的递归父类通过，78 表示没有关系。通过后逐个询问注册的引用处理器。返回假表示停止把这个引用交给下一位处理器。
6. `JavaCallReferenceProcessor.process` 对 `super` 取限定对象的类。缺失或者原类是其子类时丢弃。对非静态目标，如果限定表达式的类类型不能从原类型赋值，且当前搜索方法是父方法，则在限定类上按签名再查实际方法。查到的方法若不在搜索集合中就丢弃。`new`、匿名类和轻量引用检查各自对应的引用对象。剩余分支按归属成员合并并检查祖先递归。

## 引用列表与展示次数

BCI 409 的 `hasReference` 只控制 BCI 417 的 `incrementUsageCount`。BCI 423 仍会调用 `addReference`，后者直接追加到列表。`CallHierarchyAnalyzer.usageCount` 在 BCI 19 取得列表，在 35 读取长度，空列表或无可用列表按一次处理。随后 `addUsage` 还会按可读签名汇总。三个位置的计数作用不同。

实机对 `lineage.WireA.roundTrip` 做入向分析时，观察到 12 次追加，分别来自当前方法与接口方法的搜索。按归属成员和 JDI 引用对象编号分组，五组各有两次追加，同一组内两次的检索方法对象不同。两次追加前的内部计数都是 1，引用列表长度分别为 0 和 1。最终有五个子节点显示 `2 usages`。对照 `Wire.roundTrip`，`asA` 只显示一次。若在第二次进入时按文本范围消除重复，会抹掉 IDEA 实际返回的次数。

`WireB.roundTrip` 的对照中，`asA(WireA)` 不出现，`asBound(T)` 出现。后者的声明是 `T extends WireA`，递归父类型还包括它和 `WireB` 共享的接口。观察到上述三个 BCI 分支都被执行。只把泛型上界替换成第一个具名类，无法表示这次查找的全部条件。

## 构造器引用

`ConstructorReferencesSearchHelper.processConstructorReferences` 按下面的路径补充引用。

* 形参数量为零，或只有一个可变参数时，允许测试隐式调用。这里仅产生候选资格。枚举还逐一检查作用域内的枚举常量，确认常量引用确实指向本构造器。
* 全局作用域与 Java 文件作用域求交。在类的引用中检查 `new`，匿名类先上移一层。对解析到的构造器，严格搜索比较方法是否等价，非严格搜索比较所属类是否等价。语言级别至少 Java 8 时还查类引用的父节点是否为方法引用表达式，要求名称位置是关键字且 `isReferenceTo` 命中。
* `processSuperOrThis` 对本类检查 `this`，再按直接继承者的导航类检查 `super`。存在显式委托时要核对关键字、作用域和解析结果。没有显式委托时，对可省略参数的目标尝试隐式调用。没有显式构造器的子类用类本身作为位置，有显式构造器的子类用对应方法作为位置。
* `processImplicitConstructorCall` 排除匿名类，要求当前类的直接父类就是目标所属类。`JavaResolveUtil.resolveImaginarySuperCallInThisPlace` 在当前位置建立空实参列表，调用 `PsiResolveHelper.resolveConstructor`，再检查选中的构造器是否等价。BCI 140 记录该判断的结果。通过时送出轻量成员引用。
* 出向调用中，`CalleeMethodsTreeStructure` 补父构造器时查找的是无参声明或可创建的轻量默认构造器，条件与入向搜索不同。不要通过反转一张边表同时回答两个方向。

| 查询 | 核验结果 |
|---|---|
| `KeyCursor.KeyCursor()` 入向 | 包含隐式的 `IdleCursor()`、`GuidedCursor(int)`，也有显式的 `GuidedCursor(boolean)` 和 `KeyCursor(String)`。委托给 `this(2)` 的 `GuidedCursor()` 不在直接子节点中 |
| `TokenBatch.TokenBatch` 入向 | 唯一形参是 `String...`，出现 `NoTokens()` 和 `SomeTokens(int)`。这两个隐式调用都在 BCI 140 通过 |
| `NoTokens` 与 `SomeTokens.SomeTokens(int)` 出向 | 都没有上述父构造器子节点 |
| `Builders.references` 出向 | Java 8 的三条 `::new` 分别解析到两种 `KeyCursor` 和一种 `TokenBatch` 构造器 |
| `Builders.anonymous` 出向 | 包含两种 `KeyCursor`。以这两个构造器发起入向查询时，直接子节点中均没有 `Builders.anonymous` |
| `GraphMode.GraphMode(int)` 入向 | 两个枚举常量归到一个 `lineage.GraphMode`，使用次数为 2。无参构造器对应一次 |

上述对照限定在给定工程和构建。其他语言可注册自己的 `CallReferenceProcessor` 与 `CallHierarchyElementProvider`。仅有类型名和方法名，没有解析后的引用、作用域及其归属时，无法宣称实现了同一条路径。
