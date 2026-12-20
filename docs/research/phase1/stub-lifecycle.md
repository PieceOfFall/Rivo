# 从文件内容到声明索引，再回到 PSI

IU-263.8311.190 的平台 stub 模块、Java PSI 与 Java indexing 模块。位置为各 JVM 方法内偏移。接[源码](java-psi-creation.md)和[编译类](classfile-psi.md)。词索引、stub 索引、PSI 的语法树和当前文档有各自的版本与保留范围。

## 入口、准入和版本

1. `StubUpdatingIndex` 使用 ID Stubs，版本 45 加压缩启用位。`PersistentHashMapValueStorage` 的 `idea.compression.enabled` 默认 true，默认版本 46。输入过滤用替换后的文件类型。`acceptFileType` 没有解析定义时尝试二进制构造器，缺失或过滤器为 NONE 则 NO，过滤器为 ALL 则 YES。其余 UNSURE。慢路径对语言文件先查解析定义，缺失返回 false，再由文件节点语言查 descriptor 和 `shouldBuildStubFor`。没有通过时还可按文件类型检查二进制构造器。
2. `StubElementRegistryServiceImpl.getStubDescriptor` 先尝试基类的旧描述，再取解析定义、文件节点、语言 stub 定义和文件节点序列化器。缺任一则无新描述。`JavaIndexingPlugin.xml` 的 JAVA 定义为 `JavaStubDefinition`，`intellij.java.indexing.serializers.xml` 由 `JavaStubRegistryExtension` 绑定根与各子类型。`JavaStubDefinition.shouldBuildStubForFile` 在 9 调 `JavaFileElementType.isInSourceContent`，通过持久语言级别读取服务检查推送值非空。具体实现先看父目录再看文件。这里并不取编辑器最终的工程默认级别。
3. `StubTreeBuilder.getStubBuilderType` 先取二进制构造器，复合类型 45 用内容选择子构造器。普通语言文件 100 取 descriptor。索引器的 `calculateSubIndexer` 传 true，135 要求允许建 stub。现场调用单参数 `buildStubTree` 传 false，跳过这一项。163 把已推送属性的有序描述纳入类型。此构建的 `PushedFilePropertiesRetrieverImpl` 对目录抛错，对普通文件返回空列表。不能假定此处还把文件语言级别字符串拼到版本。
4. `StubBuilderType.getVersion` 对语言文件组合序列化器外部 ID、stub 版本、节点调试名及非空属性列表。Java 根的外部 ID 和调试名均为 `java.FILE`，常规版本 71，只有单测可加修改量。二进制使用构造器类名和版本，复合者还带子构造器版本，详见[类文件选择](classfile-psi.md)。`JavaFileSerializer` 写 compiled 布尔值和语言级别枚举序号字节，空为 -1，读时据此还原，根本身不向 IndexSink 写键。源码根传空级别，编译根按 class 版本填入。
5. `StubUpdatingIndex` 首先按文件类型尝试预建 stub，命中时重序列化，可选调试核对。该构建描述符未见 `filetype.prebuiltStubsProvider` 的 Java 注册。这里的取消原样重抛，其他 Exception 记错后继续现场建树。无子索引、空 stub 返回空。建树和序列化异常的归因分别取构造器与实际序列化类，控制流异常继续上抛。

## 在 FileContent 上建树

`StubTreeBuilder.buildStubTree(inputData, type)` 在 22 和锁内 45 两次读输入上的同一缓存键，只复用非空结果。二进制调构造器的单参数方法，复合接口默认实现会再调 `getSubBuilder`，传给双参数方法。根尚未设置时 122 设置只含自身的数组。非控制流构造异常关联插件后记错，取消及控制流异常不能变成正常空结果。

语言文件取文本，144 经 `FileContentImpl.getPsiFile` 选 PSI。临时内容先看缓存文档是否尚未提交并能取得 PSI，再按显式 PSI、输入上的缓存 PSI、从文本创建依次选择，核对工程身份。最后一条取未替换的语言文件类型，重新调用语言替换，以三个 false 和原始虚拟文件创建 PSI。新建时保存索引虚拟文件关联。

* 187 对视图的 stub 绑定根进入批处理，临时挂 `FILE_TEXT_CONTENT_KEY`，finally 清除。轻量构造器使用 `FORCED_AST`，主根取输入的轻量树，要求线程安全时用 TreeBackedLighterAST，否则取节点轻量树，按 FileContent 缓存。次根强制用各自节点的 TreeBackedLighterAST。主根的建树状态线程变量在调用前后切换。
* `getStubbedRootDescriptors` 仅列可取 descriptor 的 PsiFileImpl，绑定根优先，其余按语言 ID 区分大小写排序。主根先入数组，逐个跳过相同对象，次根只加入 PsiFileStub。每个适用根持有同一个根数组。195 完成主根顺序整理，203 发布输入缓存。
* `JavaStubDefinition.parseContentsLight` 与[普通语法树](java-psi-creation.md)共用 `JavaParserUtil.createSyntaxBuilder` 和 `JavaFileElementType.doParse`，41 取轻量树。`LightStubBuilder` 对强制树在 241 移除线程局部值。没有强制树时要有语言文件类型、PsiFileImpl 和 descriptor，根节点类型不匹配则用树包装。Java 文件在 247 经工厂建源码根。

## 轻量树怎样剪枝

`LightStubBuilder.buildStubTree(tree, root, rootStub)` 用父节点、同级下标、子列表、父 stub、直接父是否有 stub 五组栈按原有子顺序深度优先处理。95 检查取消，103 尝试建当前 stub。按节点类型查 LightStubFactory，无工厂或 `shouldCreateStub` 为假则继续传原父 stub。直接父没有 stub 而当前项有则 142 标记 dangling。156、259、308、409 的跳过判断分布在进入、首子、同级和退栈处，165 才取子项。树包装和轻量节点调用不同重载。

`JavaLightStubBuilder.checkByTypes` 跳过导入语句的子项、接收者参数、不属于参数列表的参数、lambda 的参数列表和文档注释节点。对代码块还要区分以下两种情况。

* 已展开 AST 遇 CLASS、ANONYMOUS_CLASS、箭头、双冒号或 @ 就中止“无 stub”判定，保留该块。折叠 AST 按节点级别重新词法扫描。轻量树仅对延迟的代码块节点调 `accept`。未折叠的轻量节点没有这条短路。
* `CodeBlockVisitor.visit` 的初值允许跳过。空白和注释不更新相邻记号。@、箭头、双冒号立即要求展开。记住 new，之后见左圆括号再见左大括号要求展开。处于 new 状态时分号清掉 new 和圆括号状态。出现修饰符后记住该事实。enum 或 interface 都要求展开。class 仅在前两个记号是标识符和点且未见修饰符时可继续忽略。连续两个标识符后接左圆括号或小于号也要求展开。这里判断的是后续是否还有建 stub 的必要，未据此断定块中语义正确。

## 顺序和索引键

`MaterialStubList.finalizeLoadingStage` 如果父子布局不满足要求则递归从根按子顺序前序复制，随后更新每个对象引用的列表和 id。否则收紧空间并清构造临时状态。`StubTree.getPlainListFromAllRoots` 单根取本表，多根按根数组串接。此顺序决定出现位置。

`SerializedStubTree.serializeStub` 先序列化根，再通过 `indexTree` 创建无反向引用的树。`ObjectStubTree.indexStubTree` 按平铺序号令当前 ID 等于 i，再经各 stub 的序列化器执行 `indexStub`。`StubIndexSink.occurrence` 先按索引键，再按该键的散列策略分值。第一次放单元素数组，同一值连续重复当前编号不追加，后续在最后非零项之后写入，空间不足至少扩至 4 或加倍。长度不为 1 的数组再从首个零裁掉尾部。最后包装成 StubIdList，分开写树与正向索引字节。`restoreIndexedStubs` 可仅为一个索引键恢复部分映射，缺失记空。`getStub` 的树内容长度为零时返回 NO_STUB。

## 读回、长度和现场重建

`StubTreeLoaderImpl.readOrBuild` 先 `readFromVFile`，结果为空才 `build`。入口来自 `ClsFileImpl.getStubTree` 时，默认工程直接走现场构建。

1. 20 检查 dumb 状态，只有正常模式或允许 RELIABLE_DATA_ONLY 才继续。39 排除正在处理的 PSI 相关事件。`NoAccessDuringPsiEvents` 在无写权限时直接为假，否则检查 VFS、PSI 修改、模块根、附加库变更消息是否有未投递项。索引必须是 FileBasedIndexImpl。
2. 65 记录先前是否已索引，并取缓存文档和保存状态。这些值会进入故障诊断。110 才调用 `getSingleEntryIndexData`。有返回且文件带 ID 时 139 检查长度。`checkLengthMatch` 取同项目缓存 PSI 和按文件 ID 存的索引戳。无戳放行。二进制当前字符数为 -1，否则已加载的 PsiFileImpl 优先，之后取文档最后提交内容长度，无文档为 -1。
3. `IndexingStampInfo.contentLengthMatches` 的 1、7、12、15、16 只在两个字符数都非负时比较二者，任意一个未知时通过。没有读取传入的 long 字节数字段。另一个 `isUpToDate` 还要求文档非空、已保存且已提交，再验时间戳、二进制标志和长度。这两条调用不能混用。单条长度检查也不能代表 FileBasedIndex 上游的版本校验。
4. `calculateIndexingStamp` 保存文件时间戳、字节数、二进制标志与 PSI 长度，二进制字符数 -1。存储属性 `stubIndexStamp` 版本 4。快速属性用四个整数，时间拆两半、字符数高位标二进制、字节数封顶 int 最大值，全零表示缺失。普通属性写时间、字节数和标志，字符数同字节数或二进制时不额外写字符数。
5. 长度冲突记录缓存 PSI、文档和项目等信息。149 反序列化时若缺序列化器，219 也转 `processError`。该方法记录错误并安排非模态写线程稍后保存已有文档和请求重索引。NO_STUB 返回空，其他根建不同树类型，检查反序列化未创建 PSI。
6. 现场 `build` 读虚拟文件字节并给预加载提示，构造 FileContent，非默认工程时显式关联。若有 PSI 且为文本再附视图内容。以虚拟文件为键禁止递归建树。PsiFileStub 包装为 StubTree，其他 ObjectStubBase 包装为 ObjectStubTree，无结果或 I/O 错误返回空。后续还由 compiled PSI 决定是否产生损坏占位树。

## Rivo 和下游

`76d1a4b` 的 `crates/java/src/index/cache.rs::load` 校验路径条目的哈希前缀和反序列化单元的 hash，`snapshot.rs::checked_text` 复查源文本，`update.rs::reconcile` 按新旧单元哈希决定哪些文件要更新。不能将 IDEA 中单条长度比较移植成放松内容复核的理由。仍需核实各节点工厂与键、索引上游的可用性和读事务、词候选、Java 声明查找、变更在各消费者中的传播。
