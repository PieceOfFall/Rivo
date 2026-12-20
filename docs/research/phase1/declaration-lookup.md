# 声明候选的保留、遮蔽和等价

IU-263.8311.190。接[索引写入](stub-index-keys.md)和[根的比较](root-ranking.md)。本页对比文件管理器、短名缓存与 PSI 的代码，偏移相对各 JVM 方法。单个类、类数组、成员数组和逐项回调各有自己的条件。

## Java 搜索范围

`JavaShortClassNameIndex.getClasses`、`JavaFullClassNameIndex.getClasses`、`JavaMethodNameIndex.getMethods` 和 `JavaFieldNameIndex.getFields` 都以键、工程、`JavaSourceFilterScope` 和请求的 PSI 类型取 stub 元素。短名索引版本在基类上加 2，并允许从键哈希追到文件。全名索引实现 `doesKeyMatchPsi`，比较键与类限定名。是否在某次查找调用该检查还要沿索引读路径确认。

`JavaSourceFilterScope.contains` 先要求原范围包含该文件且能取得工程文件索引。CLASS 只认库类。其余允许 Java 源码根集合中的文件，库源码必须额外满足 includeLibrarySources 或原范围强制搜索库源码。默认构造的 includeLibrarySources 为 false。编译类可以有附加源码跳转，同时该源码文件不在默认查名范围内。

## 全限定名

`JavaFileManagerImpl.doFindClasses` 从全名索引取类。缺所属文件直接断言，文件身份取自视图。160 调 `hasAcceptablePackage`。仅 CLASS 逐层检查路径段，直到 class 根、无父目录，或库内在 94 识别到多版本目录。107 用 `PsiNameHelperImpl` 按工程级别检查目录段是标识符。非 class 不做此处检查。

* `findClass` 按结果序访问，首项成为当前最优，97 用 `scope.compare(新文件, 已选文件)`，严格为正才替换。平手保留先到者。
* `findClasses` 对零、一项各自直接返回，多个在 92 对文件对使用反向参数的比较器快速排序，再取类。没有统一折叠同名对象。
* `hasClass` 对恒真谓词只查非空，其余逐项直到通过。`findPackage` 同时考虑包目录与直接按包名查到的文件，二者都空才没有包。

这是单个 Java 文件管理器的阶段。上层 facade 还可以合并其他 finder、调整范围和执行可见性过滤。

## 相同短名的类

`PsiShortNamesCacheImpl.getClassesByName` 按短名枚举后，用原范围再查一次文件。没有限定名的直接追加。每个限定名维护用于下一次比较的列表，另有最终输出列表和延后移除集合。

1. 没有旧列表时 307 放入当前项。否则在 232 比较 `scope.compare(旧文件, 当前文件)`。旧文件排名高则 242 跳回下一项，既不放入结果也不覆盖旧列表。
2. 当前文件排名高则 268 将旧类放入延后移除集合，278 把**当前项**存入新列表。平手时 291 同样只向新列表存当前项。两处都由局部变量槽 8 取值，旧类在槽 14。该区别通过指令核对。
3. 317 替换该名的比较列表，329 追加当前项。遍历结束后 347 才从结果移除被遮蔽的类。因此 A 与 B 同限定名且排名相同，随后 C 比 B 优先时，这段方法只会令 B 进入延后移除，A 先前已在结果中。此为控制流推导，实际还受输入顺序及类对象的 equals 影响。

## 方法、字段和限量处理

`getMethodsByName/getFieldsByName` 先用上述类型索引，再 `filterMembers`。116 逐项检查取消，132 复核原范围，142 放进带自定义散列策略的集合，154 只把首次加入的项按原次序追加到结果。散列从所属类名的 hash 开始，类名为空时用类对象 hash，无类从 0 起。方法再加 37 倍形参数。相等性委托 `PsiManager.areElementsEquivalent`。

`getMethodsByNameIfNotMoreThan` 在 58 直接对给定范围调用 `StubIndex.processElements`，收集器在当前长度等于上限时才拒绝下一项，69 再过滤。字段对应方法相同。先限量后去重，过滤完不再补足。三参数的 Java `processMethodsWithName` 在 42 直接用原范围。带 IdFilter 的方法、字段和类回调重载会额外包 JavaSourceFilterScope。回调的停止条件由处理器返回值决定，不经过上述数组去重。

## 元素等价的实际调用

`PsiManagerImpl.areElementsEquivalent` 在 0 检查取消，5 同一对象直接通过，包括两者均为 null。仅一方为空返回假。22、32、42 依次尝试 equals、左向 isEquivalentTo、右向 isEquivalentTo。普通 Java 源类和 Cls 类的对应实现都委托 `PsiClassImplUtil`。

* `isClassEquivalentTo` 非同一对象时要求对方是有效类，隐式类标志相同。非隐式类要有名字，先查 hash，再查相等。两边具名且有全名时要求全名相等，267、273 查原始元素，再查原文件、文件上 ORIGINAL_FILE 的共同指向或互指。若仍不是同一来源，424、433 检查各自所属工程的库类，442、457 检查源码。只要双方都分别是源码或库类，就能通过此分支，没有要求两个库根相等。
* 一方有全名而另一方没有时失败。两边无全名的特殊比较只给两个类型参数。187、194 查序号，208 判断两者 ORIGINAL_CONTEXT 是同一个非空对象。否则 237 对有序参数对作递归保护，再比较各自 owner。只有明确的 false 才失败，递归保护返回空不按 false 处理。
* `isFieldEquivalentTo` 要求对方有效、名称相等、两边所属类都存在且等价。`isMethodEquivalentTo` 要求有效同名、99 所属类等价、形参数相等，200 对每对形参以独立的 visited 集合调用 `compareParamTypes`。不比较返回类型，也没有另加 static 或构造器标志条件。
* 数组逐层递归。两个类类型在 102、111 解析，把两个规范文本加入 visited。若都解析为类型参数，名称、序号和上界个数均须相同，按顺序逐一比较上界。259、273 任一上界的规范文本已出现则失败，289 递归时沿用当前集合。其他类类型 310 直接比较解析结果，两个解析都为空时会命中管理器的对象同一性。普通类的泛型实参不再逐个比较。其他类型用类型自身 equals。这里和[跳转时的擦除规则](classfile-navigation.md)分属不同调用方。

## 三个短名扩展如何合并

`JavaIndexingPlugin.xml` 为 `PsiShortNamesCache` 选择 `CompositeShortNamesCache`。默认工程不取扩展。正常工程从项目扩展列表读取，`withoutLanguages` 合并需排除的语言集合，按各实现返回的语言过滤。`java.shortNamesCache` 有 Java、Groovy 和 Kotlin 三个声明，不能预设实际工程会激活全部。Java 与 Groovy 的这两个实现沿用基类返回 ANY，Kotlin 覆盖为 KotlinLanguage。

* 普通数组查询对首个非空数组原样保留。第二个非空数组才建立 HashSet 加入前后两者，此后不保证插入顺序。逐项回调则依扩展表顺序处理，任一 false 停止。限量方法查询在 59 对每个扩展分别传完整上限，68 判断某个返回数组长度恰好等于上限，82 直接返回该数组。之前积累的结果在这条路径不会合并。若无此项，最后合并也没有全局二次截断。字段同理。
* `GroovyShortNamesCache` 按名查类时先查 Java 短名键加 GrSourceFilterScope，再查 Groovy 脚本类。按名取方法数组先合并注解方法再普通方法，逐项处理的顺序相反。字段用 Groovy 字段键。两个限量重载都直接调普通取数组接口。
* `KotlinShortNamesCache` 使用默认 false 的线程局部 disableSearch。类查询限制项目文件并排除 kotlin_builtins，先查 Kotlin 类或对象，再查文件外观，按 FQ 名经 Kotlin 的 JavaElementFinder 取类。名称冲突一般记错并继续，DefaultImpls 有独立子名转换。方法和字段在 disabled 或 dumb 时不提供这些候选。方法先经 KotlinFunctionShortNameIndex 取得 light methods，再从访问器名字反推属性，筛掉私有或 JvmField 的相应属性访问器，并要求方法名相同。字段选择 backing field。数组以可取消 HashSet 收集，限量入口对负数抛异常，并在集合大小达到上限后停止收集下一项。

## Rust 对应

`76d1a4b` 在 `crates/java/src/index/snapshot.rs` 提供 named 和 types_named，`resolve/equivalence.rs::source_equivalent` 针对已选二进制根，要求同限定名桶恰有两个项目、另一个为可用来源、候选种类和形参数相同且只有一个结果。`equivalent_param` 对未知立即失败，检查类型名字、维度及类型参数上界，另有深度限制。这个函数比上述 PSI 通用等价判定有更多调用前提，不能把约束外推到所有候选。仍要跟踪 facade 各 finder、索引文件枚举与方法选择。
