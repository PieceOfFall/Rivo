# 父方法查询、去重与异常

IU-263.8311.190。补充 [Java 调用层级](calls-java.md) 的父方法来源。偏移按所在方法。这里把[层级签名](method-hierarchy.md)的边与交给查询消费者的结果分开。

## 两个查询

`PsiSuperMethodImplUtil.canHaveSuperMethod` 排除构造器、禁止 static 时的静态方法、要求检查访问时的 private、无所属类及 Object 自己。`findSuperMethods(method,checkAccess)` 只用该布尔值控制这个入口过滤。`findSuperMethodSignatures` 在 22 创建参数，包含原方法、可选 parentClass、checkBases=true、传入的 allowStaticMethod、jlsOnly=true。25、28 查询全量，再按顺序还原方法数组。普通四参构造则把 jlsOnly 设为 false。参数有效性要求方法和可选类均有效。

`SuperMethodsSearch` 用 `UniqueResultsQuery` 包装可扩展查询，哈希和相等取实际方法，替换器不同不会单独保留。`intellij.java.indexing.serializers.xml` 声明了 `MethodSuperSearcher`。

* `processQuery` 在 29 取层级签名，只遍历可访问直接父边。90 先要求当前签名是父签名的子签名，106 处理该父边，109 为 false 时结束。
* `addSuperMethods` 在 23 要求没有指定父类，或指定父类继承或等于候选所属类。33 的 `isAcceptable` 要求双方 static 位相同，静态方法须明确允许，44 还要以派生方法为位置通过 resolve helper 的访问判断。
* 成立后，指定了父类且不等于候选类同时又禁止 checkBases 时，60 跳过该项。其他情况 83 直接交给消费者，停止向该支更高处查找。前一组条件未成立才递归更上层，125 再查子签名。140 递归的布尔结果在 143 被 pop。外面还有 QueryExecutorBase 对消费者返回 false 的保护。
* 同一扩展点还声明了 Groovy 的 `GDKSuperMethodSearcher`。其入口只允许 GrMethod，排除 static、无所属类和已经有可访问父边的方法。该实现不读取 jlsOnly。剩余查询 DGM，排除方法或导航元素等价且只留扩展签名相符者。比较接收方时优先用导航方法首参的擦除，否则取所属类类型。按方法调用转换关系移除较弱候选，最终优先交付非空参数表的导航方法所对应的层级签名。普通 Java PSI 方法在入口已被排除。DGM 贡献者的完整来源另需沿 Groovy 实现核实。

`DeepestSuperMethodsSearch` 独立创建查询。`JavaIndexingPlugin.xml` 的 `MethodDeepestSuperSearcher` 在 26 先将根方法加入结果集合。每次递归在读动作内取 `findSuperMethods`。无父方法且 63 首次加入集合才 73 交给消费者。因此根本身没有父方法时这里不输出根。第一条父边开始另建 guard，加入根，深度优先共享此集合，已见即放行且不再下钻。134 的递归 false 向外传播。单项入口用 findFirst，多项入口用 findAll。调用树自身另行处理原方法。

## 同版 Query 的执行顺序

1. `ExtensibleQueryFactory` 通过 `SmartExtensionPoint.getExtensions` 取得执行器。47 取扩展点列表，进入锁再查缓存，93 注册监听。119 将扩展点列表加在显式注册项之后。显式增删会清缓存。区域替换和扩展增删也清缓存、移除监听并清掉旧点引用。`QueryFactory.createQuery` 把取到的列表交给 ExecutorsQuery。
2. `ExecutorsQuery.processResults` 按列表逐项在 37 检查取消，46 执行，false 在 55 终止。IndexNotReadyException 跳过，ProcessCanceledException 原样抛出，CancellationException 在 77 包为 CeProcessCanceledException。其他 Exception 在 88 记错误，日志调用正常返回后继续。未实际加载的扩展不能仅凭 XML 认定执行过。
3. `MethodSuperSearcher` 用 `QueryExecutorBase(true)`。只有要求读动作且 44 当前没有读权限，才进带参数有效性判断的 Runnable。64 非 DumbAware 且有项目时 104 在 smart mode 运行读动作，否则 117 运行普通读动作。已有读权限的路径在 129 直接调 processQuery。包装的消费者用 AtomicBoolean 记住停止信号，第一次 false 后不再交付。
4. `AbstractQuery.forEach` 默认给消费者加锁，`doProcessResults` 用线程局部标记防止同一查询重入，finally 删除。`allowParallelProcessing` 返回的包装器省略这把消费锁。`UniqueResultsQuery` 每次处理建立新同步集合，`MyProcessor.process` 在 0 检查取消，11 映射，22 查重，37 先调用消费者，48 才加入键。逐次集合操作同步没有把这三步合成一次原子操作。
5. `findFirst` 通过接受首项、记录后返回 false 的处理器实现。`findAll` 在 13 建可取消收集器，19 遍历。在单元测试模式或内部模式且结果超过一项时 43 还按对象 identityHashCode 降序排序。普通模式保留收集顺序。模式开关在类初始化读取，不由仓库测试开关决定。

Rust 对照为 `crates/java/src/resolve/dispatch.rs::edges` 的 Java 虚调用分流、`dispatch/incoming.rs::first_signature` 的先序查找和 `virtual_callers` 的祖先查询。首个签名查找、直接父方法查询、最深祖先输出和单次引用去重是不同范围。尚需反查引用扩展、搜索范围和索引任务的执行。
