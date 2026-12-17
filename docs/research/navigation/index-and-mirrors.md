# 索引中的名称、源码附件和调用身份

同一段 Java 代码有三个彼此独立的问题。索引中有没有这个名字，找到的 PSI 能否跳到源码，该 PSI 能否提供调用树。把三者都折叠成一个路径和行号，会丢掉局部类、匿名类和重载的区别。

## 名称怎样进入索引

* `JavaMethodStubSerializer.indexStub` 记录有名称的方法，也包括显式构造器。普通符号提供器拿到元素后才排除构造器。在索引入口就删掉名称，会影响同名项的打分、贡献器的过滤集合和其他查找途径。
* `JavaFieldStubSerializer` 单独写字段名。`JavaClassStubSerializer` 对隐式类、匿名类和普通类分开处理。匿名类有基类短名索引，匿名内部类不写普通类短名。完整类名另有索引。某个短名缺少完整类名时仍可能被短名检索。
* `ObjectStubTree.indexStubTree` 按树的先序访问，`StubIndexSink` 按索引键聚合每份输入的名称和声明编号。收集时保留名称到所有声明的映射。同名方法不会简单覆盖前一项。
* 在本次的 Java 方法索引中，`CollectionFactory.createCustomHashingStrategyMap` 使用 `Object2ObjectOpenCustomHashMap`。表初始容量为 32，预期元素数 16，装载因子 0.75。Java 字符串按 UTF-16 单元递推 `h = 31 × h + c`。`HashCommon.mix` 取 32 位乘积 `u = h × 0x9e3779b9`，再取 `u xor (u >>> 16)`，以容量减一取掩码。槽位冲突时向后线性探测，比较键本身。插入后超过阈值时翻倍，按旧表从高到低的槽位顺序重新插入。枚举时也从高到低。这与[贡献器只检查哈希值的过滤器](choose-by-name.md)有不同的冲突行为。

## 文件内顺序与旧索引

`StubIndexEx.processAllKeys` 通过组合索引、映射归约索引和临时更改存储访问持久存储。`VfsAwareMapIndexStorage` 可在适用条件下使用 `KeyHashLog` 缩小范围。直接遍历分支经 `ValueContainerMap`、`PersistentMapImpl.processKeys`、`PersistentEnumeratorBase.iterateData` 到 `AppendableStorageBackedByResizableMappedFile.processAll`。有未保存更改、目录过滤、旧索引或不同插件时，不能直接把一个新文件内的哈希表顺序当作全局排序规则。

在 `ContributorsBasedGotoByModel.lambda$processContributorNames$0` 的 BCI 10 记录已通过匹配的名称，再记录每个名称的排序结果和最终行号。实验把只有大小写不同的方法放到同一文件，每轮只查询其中一组。八组分别有 2、5、12、17、21、25、41、66 个名称，覆盖扩容边界。

| 对照 | 189 个名称中的变化 |
|---|---|
| 从空索引分别读正序和反序声明，用上面的槽位算法重算 | 两轮预测与实机各自的首次枚举完全相符 |
| 同一索引中反转源码 | 原有键的枚举和名称排序位置都没有改变。跳转行号随声明移动 |
| 同一索引中再加入 27 个无关方法 | 原有键的枚举和名称排序位置仍没有改变 |
| 保留反序源码，另建全新索引 | 93 个键的枚举位置与复用索引时不同，31 个最终位置不同 |

这组结果只能用于说明本构建在这些输入下的顺序。跨文件的首次入库次序、方法集合迭代次序和并发贡献器的完成次序都能影响完全同分的结果。`live.py` 的 `VectorPlane` 对照中，类位置始终先到，字段与方法具有相同的限定名，切换运行实例后部分字段与方法交换位置。`replay.py` 仍逐项对比原顺序。

## 从 JVM 类文件建立 Java PSI

`ClassFileStubBuilder` 和 `StubBuildingVisitor` 分离 JVM 存储与 Java 可见声明。

1. `visitInnerClass` 区分成员类、局部类和匿名类。没有内部简单名的分支用于匿名类，有内部简单名但没有外围类记录的分支用于局部类。不能把所有二进制名称中的 `$` 都变成点。局部与匿名类不生成普通成员类的完整限定名。处理编译器加入的编号时还要检查实际的内部类属性。
2. 字段过滤合成项，记录类生成的私有终态字段另有处理。方法过滤合成项、类初始化器与匿名类构造器。对枚举的 `values`、`valueOf(String)` 和由记录类的 `ObjectMethods` 引导生成的 `equals`、`hashCode`、`toString` 有单独判断。后者用 `FirstPassData` 的信息，不应仅凭方法名排除用户实现。
3. 构造器采用类的简单名。先尝试泛型签名，回退到 JVM 描述符时处理枚举的 `String,int` 前缀和非静态内部类的外围实例参数。形参、参数注解、局部变量表中的索引有不同的偏移。
4. 名称贡献器取得编译 PSI 后，仍要执行普通的成员过滤、重写判断与[同名比较](choose-by-name.md)。带源码的依赖仍然属于库。

## 从编译声明到导航位置

`ClsFileImpl.getNavigationElement` 先询问自定义策略，普通 Java 分支交给 `JavaPsiImplementationHelperImpl.getClsFileNavigationElement`。源码根依次来自所含库、SDK 和合成库，按包路径和 `SourceFile` 记录查找。多版本归档另有 `META-INF/versions` 逻辑。文件存在还要验证它能提供 Java 类。

缺少 `SourceFile` 时，`ClsClassImpl.getSourceFileName` 在 BCI 22 取类文件名。`obtainSourceFileNameFromClassFileName` 依次查找第一个 `$` 和扩展名前的点，截取前缀并追加 `.java`。Java 8 用 `-g:none` 编译的 `Atlas.class` 仍能对应 `Atlas.java`，同一文件的次顶级类 `Pin.class` 却只能尝试 `Pin.java`。保留 `SourceFile` 时两者都能对应 `Atlas.java`。见[五组编译元数据测试](../../../crates/engine/tests/analysis/libraries/navigation/parameter_names.rs)。

`ClsClassImpl.getSourceMirrorClass` 对顶级类在源码文件的类列表中按简单名找对应项。一个 `.java` 文件可以同时声明多个顶级类。对嵌套类先找到父类的源码对应项，再在直接内部类中按名称查找。该步骤不会遍历所有方法体去找局部类。`ClsMethodImpl.calcSourceMirrorMethod` 在对应的源码类中找当前类声明的同名方法，以 `MethodSignatureUtil.areParametersErasureEqual` 筛选。改了参数类型的同名方法可以无法映射，即使该源码文件仍用于其他声明。

以下结果来自[同一份 Java 8 文件](../../../tests/fixtures/navigation/reference/nesting/WidgetManager.java)。`search_symbol` 打开 `include_external`。表中数字为源码行号，两个纯二进制位置分别是 `WidgetManager.class` 和 `ModeFlag.class`。

| 请求 | 工程源码 | 只有字节码 | 匹配附件 | 错位附件 |
|---|---|---|---|---|
| `LumenWorker` | 13、28 | 外围类 | 外围类 | 外围类 |
| `linkWorker` | 17、21、29、36、46 共五处 | 两个位置 | 46、36 和外围类 | 两个位置 |
| `visitWidget` | 4 | 接口文件 | 4 | 4 |
| `WidgetManager$Emitter` | 34 | 外围类 | 34 | 34 |
| `startWidget` | 8 | 外围类 | 8 | 外围类 |
| `outerAnchor` | 12 | 外围类 | 12 | 12 |
| `enumOnlyMarker` | 43 | 枚举文件 | 枚举文件 | 枚举文件 |

错位附件保留相同的包、类与文件名，只把 `startWidget(int)` 改成 `startWidget(long)` 并改名全部 `linkWorker`。每种布局下，`analyze_calls` 查询 `linkWorker` 仍有四个候选身份。局部类的两个声明在调用展示中使用相同的简写。`outerAnchor` 的出向调用只在项目源码中出现。带匹配附件时能导航到方法，也能在 `startWidget` 的入向分析中找到源码引用，但不会自动给编译 PSI 补上可遍历的方法体。

### 从源码参数到擦除后的签名

* `ClsMethodImpl.calcSourceMirrorMethod` 在 BCI 7 先找源码类，21 调用 `findMethodsByName(name, false)`，48 逐个比较擦除后的参数。命中后在 56 立即返回。参数名、方法体和返回类型不参与这一步。
* `TypeConversionUtil$3.visitClassType` 在 BCI 9、24、38、43 区分类的原始类型与类型变量。`typeParameterErasure` 和 `typeParameterErasureInner` 继续处理左边界、递归引用和无界变量。例如 `<T extends A.Link, U extends T>` 中的 `U[]` 会保留一层数组，元素按 `A.Link` 的解析结果比较。
* `PsiClassReferenceType.resolveGenerics` 经 `PsiJavaCodeReferenceElementImpl.resolve`、`PsiScopesUtil.resolveAndWalk` 和 `treeWalkUp` 查找作用域。`PsiJavaFileBaseImpl.processDeclarations` 还会走 `findExplicitDeclarations`、同包与 `processOnDemandPackages` 等分支。`ClassResolverProcessor.execute` 和 `dominates` 处理同名候选优先级。仅对比类型短名会漏掉词法遮蔽和两份不同包里的同名类型。
* 在 Java 8 实机样例中，附件声明的 `String` 指向所属类的同名成员类型，而编译签名是 `java.lang.String`。该方法仍指向类文件。相邻的方法通过导入的外围类、父类成员、按需导入或类型变量左边界解析到相同类型，仍能跳到源码。[搜索与调用测试](../../../crates/engine/tests/analysis/libraries/navigation/signatures.rs)覆盖这两种方向。

### 哪些 java.lang 类型会进入隐式导入

`PsiJavaFileBaseImpl.processImplicitImports` 在 BCI 107 取当前位置的语言级别，119 为 `java.lang` 安装 `JavaLangClassesFilter`，128 继续处理包。过滤器在 35 查表，53 比较语言级别，60 跳过尚未引入的隐式类，64 把其他候选交给原处理器。显式导入与普通按需导入走各自的分支。这个过滤器的列表与 SDK 中所有 API 的引入时间表不同。

| 隐式名称 | 本构建的最低语言级别 |
|---|---|
| `Module`、`ModuleLayer`、`ProcessHandle` | 9 |
| `Record` | 16 |
| `WrongThreadException` | 19 |
| `MatchException` | 21 |
| `ScopedValue` | 21 预览版 |

`PsiJavaFileBaseImpl.getLanguageLevelInner` 在常规库文件上进入 `JavaPsiImplementationHelperImpl.getEffectiveLanguageLevel`。排除已指定级别和模块源码后，在 BCI 125 查库类文件。`getClassesLanguageLevel` 按源码根下的相对目录找编译根。`getPsiFileInRoot` 优先查和文件同名的类，再查同目录可解析的类。找不到时可回退到项目设置。

`ClsFileImpl.buildFileStub` 的 BCI 82、85 和 97 读主版本号，`ClsParsingUtil.getJdkVersionByBytecode` 减 44，按 `JavaSdkVersion` 的上限取语言级别。BCI 124、127、135 处理次版本号 65535 对应的预览标记。`LanguageLevel.isLessThan` 用枚举序比较，同一版本的普通级别排在预览级别之前。

JDK 25 工程加载以 8、9、15、16、18、19、20、21、24、25 为目标编译的十份库。给每份库使用同一套按需导入名称，记录七种受过滤类型及两个对照类型。目标版本为 8 的库可通过按需导入绑定自定义 `Record`。从 16 开始，隐式导入也提供了同名类，无法唯一解析，导航保留编译方法位置。同一个现代 JDK 还会为 `WCand` 提供 `wrongMethodSymbolCandidate`，这项真实的符号结果会占用页内位置。

### 对候选顺序与参数名的影响

`PathProximityComparator.isCompiledWithoutSource` 在 BCI 11 取导航目标，17 比较对象身份。`ClsMethodImpl.getNavigationElement` 在 62 取源码方法，71 转到对应声明，未命中时在 90 取自身。相同类文件中的两个方法因此可以获得不同的排序权重。见[邻近度比较](choose-by-name.md)。

`ClsParameterImpl.calcName` 先检查参数名是否为自动生成（BCI 9）。编译存根中存在的名字直接在 16 取出。其余参数在 37 查找源码方法，在 66 至 81 按参数位置读取名字。没有匹配的源码方法时才在 96 取自动生成的名字。

## 展示名不是 JVM 签名

`JavaUsageViewDescriptionProvider` 和 `JavaFindUsagesProvider.getNodeText` 调用 `PsiFormatUtil.formatMethod` 时使用不同的显示选项。前者的长名使用 257 和 2，后者的完整节点文字使用 263 和 3，并可带所属类。类型经 `getPresentableText(false)` 展示，泛型、数组和可变参数都影响文字。方法参数默认显示前七项，超出后追加 `, ...`。

[八参数重载样例](../../../tests/fixtures/navigation/reference/arity/Endpoint.java)中，两个 `send` 方法只有最后一个参数的类型不同。按名称查询时保留两个歧义项，提示出的可读签名都以省略号结束。在 `run` 的调用树中这两项按可读签名合并成两次使用。完整身份、用户看到的签名与导航位置需要分别保留。
