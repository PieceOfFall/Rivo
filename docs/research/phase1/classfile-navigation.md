# 编译声明如何找到源码

IU-263.8311.190 的 `ClsFileImpl`、`JavaPsiImplementationHelperImpl`、`ClsClassImpl`、`ClsMethodImpl`、`ClsFieldImpl` 和 `ClsParameterImpl`。接[类文件的 PSI 与镜像](classfile-psi.md)。以下偏移均相对各 JVM 方法。库源码能改变文档和导航位置。它和用 class 内容检查重载、读取注解的入口有不同的缓存与判定。

## 文件导航的先后次序

1. `ClsFileImpl.getNavigationElement` 在 3 遍历 `ClsCustomNavigationPolicy`。逐项忽略空和 `IndexNotReadyException`，首个非空在 53 返回。普通路径缓存目标所属文件的虚拟文件，依赖当前文件、目标虚拟文件和 `FileIndexFacade` 的根变更跟踪器。空目标或同文件返回自身，否则再通过项目 `PsiManager.findFile` 取 PSI，未获结果也返回自身。
2. `JavaPsiImplementationHelperImpl.getClsFileNavigationElement` 检查第一个类，若是 `ClsClassImpl`，49 取 `getSourceFileName`。优先用 stub 的 SourceFile。缺失时按文件名截取第一个美元号之前的部分，若没有美元号才找第一个点，再无则取全名，加 .java。前面加包路径，默认包只用文件名。此处只要求最终文件是 `PsiClassOwner`，同名类的筛选在后面。
3. 94 调 `JavaMultiReleaseUtil.getVersion`。只对 ArchiveFileType 的根向上查找严格位于根的 `META-INF/versions/整数`，版本必须映射到标准语言级别且至少为 9。无版本时按普通相对路径。存在版本时 135 从版本目录算相对路径再到归档根查基础文件。**有基础 class 时只找相应版本目录的源码**。无基础 class 时先查版本目录，若其文件为空才在同一源码根退回普通路径。若取得文件却无效，后面的过滤不再触发这个回退。
4. 没有上述首类时可用模块声明。JRT 模块根的名称不匹配就跳过，否则在根下找 module-info.java，要求 Java PSI 内模块名相同。没有可用 finder 返回原件。243 开始枚举源码根，映射为文件，过滤空与无效文件，转 PSI，应用对应谓词，290 取首个，全部失败返回原件。

## 源码根有三段顺序

`findSourceRoots` 在 10 取包含该二进制的库，28 按 symbolic ID 的显示名排序。每个库只用 SOURCES 根，保留库内次序。`getEffectiveRoots` 对 ROOT_ITSELF 直接取根，对 ARCHIVES_UNDER_ROOT 只从直接子文件取归档根。递归模式遇到已识别的归档根就加入列表并停止向该节点下钻。无效 URL 不贡献根。

66 取包含该二进制的 SDK，84 同样按显示名排序，在 SDK 内取 SOURCES 对应的有效虚拟根。最后按 `AdditionalLibraryRootsProvider` 的扩展顺序取附加库，仅保留 `contains(file, false, true)` 后的源码根。189 和 194 依次连接三个流。此处没有统一的全局去重、按路径字典序排序或优先选择操作系统当前 JDK 的步骤。

本构建有 9 个附加库提供器声明，包括数据库的 `DbSourceSetContributor`、Java 的 `AlternativeSdkRootsProvider` 以及 7 个 JavaScript/TypeScript 相关声明。Java 分支先看 `index.run.configuration.jre`，`lib/util-8.jar!/misc/registry.properties` 默认 false 且要求重启。开启后取实现 `ConfigurationWithAlternativeJre` 且启用路径的运行配置，按值查项目 JDK 表，滤空去重，打包 SOURCES 与 CLASSES。`reindexIfNeeded` 比较附加库集合对象身份，变化时安排写动作并请求必要的依赖重扫。不能把已声明扩展一律算作当前项目的有效库。

## 脚本策略

`psi.clsCustomNavigationPolicy` 的声明对应 Kotlin 的 `ScriptDependencySourceNavigationPolicyForJavaClasses`。同名的 Kotlin 自有扩展点是另一张表。该策略要求首类为 ClsClassImpl、能取得 class 根，再以根的 URL 在工作区快照中找 KotlinScriptLibraryEntity 并将其源码 URL 去重，转换成存在的虚拟文件。没有源码直接放行后续策略。按 SourceFile 名在合并的非 classpath 目录范围用 `FilenameIndex` 查找，有效的类所有者文件中须有等价类才返回该文件。类的策略在顶层用 `singleOrNull`，嵌套类先递归查外部类。方法按本地同名与参数擦除，字段按本地同名。这里的单类限制和普通导航的首个同名选择不能互换。

## 从文件落到具体声明

* 类、方法、字段各自调用策略表，忽略索引尚未就绪异常。`ClsClassImpl.getSourceMirrorClass` 在 22 可以转交给 DELEGATE_KEY 的编译类。顶层要求父为类所有者文件且 53 的文件导航结果与父不同，73 枚举类取第一个同名者。内层 140 递归取父类的源码类，154 查直接内部类。父为 null 抛无效元素异常。导航成功再取源码类自己的导航目标，`package-info` 还可返回父文件导航得到的 Java 文件。找不到或索引未就绪保留编译类。
* `ClsFieldImpl` 从所属类的源码映射查 `findFieldByName(name, false)`，再取字段导航目标，不查继承。`ClsMethodImpl.getSourceMirrorMethod` 使用项目 PSI 依赖缓存。`calcSourceMirrorMethod` 在 7 查类，21 用 `findMethodsByName(name, false)`，48 逐一比较 `MethodSignatureUtil.areParametersErasureEqual`，56 返回首个相符者。`getNavigationElement` 取其导航元素，找不到或索引未就绪返回编译方法。
* `ClsParameterImpl.getNavigationElement` 先定位它在编译参数列表中的索引。所属方法能跳到另一个方法且目标列表长度足够时，取同一下标参数。各项检查失败都返回自身。这里既不查参数名也不按局部变量表槽号匹配。

### 擦除比较中的例外

`areParametersErasureEqual` 先比较参数个数，然后以 EMPTY 替换器取两个签名。策略先短路对象同一性，再用 `areSignaturesEqualLightweight` 拒绝构造器标志不同、名称不同、参数数目不同、基本类型和非基本类型混配或基本类型不等。仅双方均为构造器且至少一个为层级签名时豁免名称比较。返回类型不参加本次判断。

`areErasedParametersEqual` 比较按各自签名替换器调用 `TypeConversionUtil.erasure` 得到的参数数组，`MethodSignatureBase` 可复用已算结果。擦除数组不一致仍有一条窄分支。方法类型参数数目必须同为非零且相等，各个不等位置需解析到相同序号的方法类型参数，交集上界须多于一项、等长且集合相等，随后还要完整签名相等。`areSignaturesEqual` 尝试正反两个方向的统一替换器。`checkSignaturesEqualInner` 要求可构建该替换器、擦除相等或满足上界顺序例外，并且应用替换器后每个形参类型相等。这个例外会被只比较 JVM 描述符的实现遗漏。

## Rivo 对照和未决项

`76d1a4b` 的 `crates/classpath/src/calls/attachment.rs::attached_location` 先判 SDK 二进制和源码开关，读 `View::CallTarget` 的 binary_source，再检查 SDK 源码根、包和类型全名。`source_signature/mirror.rs` 分别用 Binding 与 SdkMirror 视图，`Mirror::method` 按 owner、kind、名称与 `Signatures::matches` 取首个。`catalog.rs` 会在读成员前过滤 META-INF。需要继续逐项核对签名替换、库与 SDK 归属、同名源码和附加根的可用性。本页只记录静态选择算法，没有替换产品中的签名或档案选择。
