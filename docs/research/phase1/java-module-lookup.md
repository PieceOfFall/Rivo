# Java 模块名怎样变成声明候选

IU-263.8311.190。沿 `PsiJavaFacadeImpl.findModule(s)`、`JavaFileManagerImpl`、`JavaModuleSearch` 与 `JavaIndexingPlugin.xml` 注册的 `JavaModuleSearcher` 核对。以下数字是所列方法内 JVM 指令偏移。JPMS 名字与[工程模块名和依赖顺序](module-order.md)分开处理，查询产物会影响引用、导入和访问检查。

## 查名、缓存和基准范围

* `findModule` 委托复数方法，结果恰一个才返回。索引构建期按 `DumbUtil.mayUseIndices` 直查或给空表。普通路径在项目上保存两级并发映射，外层 scope 用软键软值，内层名字用弱值。值含整个候选集合，依赖项目根和 `PsiJavaModuleModificationTracker`。后者加上 dumb 模式修改计数。VFS 事件按批次最多增一次，要求取得 file，且为同名 `module-info.java` 或大小写不敏感的 `MANIFEST.MF` 普通文件、任意删除、或 name 属性变化之一。这里没有按每一次 Java 表达式编辑失效。
* 文件管理器包一层 `LibSrcExcludingScope`，要求有 project，在原 scope 内，排除仅属 library source 且不属 library classes 的文件。`JavaModuleSearch.search(...).findAll()` 后再用原范围排序、升级。`JavaModuleSearcher.execute` 有名字时用传入范围，无名分支建立项目 allScope，按三类索引先后将全键加入 LinkedHashSet。遍历每名先查取消，最后扫描工程模块。中途 processor 返回 false 均可中断。
* 按名的 `processModulesFromIndices` 依次执行 58 显式模块、120 清单、203 无清单归档。各分支逐项查取消，记入命中的名字再向同一个 processor 交付，清单缺祖父根跳过。`namesWithResults` 用于控制后续工程模块回退，同名命中不会在这里挡住后面的索引。

## 显式模块版本筛选

`JavaModuleNameIndex.getModules` 在 [JavaSourceFilterScope](declaration-lookup.md) 读 `java.module.name` stub。只有集合大小大于一才在 60 进入 `filterHighestVersions`。它取各结果的非空 class root 去重，对每个根执行如下过程。

1. `getSortedFileDescriptors` 用整数逆序 TreeMap。先放根的 `module-info.class`，键用模块特性起始版本 9。再看 `META-INF/versions` 的直接孩子，只要孩子下有同名 class 就以孩子名解析的十进制整数 put。解析抛 RuntimeException 时使用 Integer.MIN_VALUE。键相同后写覆盖，含版本 9 与根重合。
2. 逐根从大到小，在 172、179、182 判断是否尚未选中且路径合法。直接父是根或版本号至少为 9 即合法。第一个合法项保留，其余**枚举到**的项在 195 加入排除集。与全体原候选按文件做差。被 map 同键覆盖、没有 class root、从未被枚举的描述符不会因未胜出自动删除。这个分支没有用当前项目 JDK 作上限。

## 两类自动模块

| 输入 | 索引与条件 | 键 |
|---|---|---|
| manifest 文件 | `java.source.module.name` 版本 6，按替换前 Manifest.mf 类型，依赖内容。读 `Manifest` 抛 IOException 为空 | 主属性 `Automatic-Module-Name` 有值就用。没有时要求父名忽略大小写为 META-INF，祖父无父且扩展名忽略大小写为 jar，才从去扩展名的文件名生成 |
| 没有清单的归档 | `java.auto.module.name` 版本 7，目录参与，内容不参与。ArchiveFileType、目录、无父、jar 扩展名且找不到 `META-INF/MANIFEST.MF` | 文件名去扩展名后生成 |

两者查键都使用 `JavaAutoModuleFilterScope`。`contains` 先查父范围，24 的目录分支直达 90。文件分支取祖父，要求有项目且祖父等于 source root 或 class root。96 统一用 `JavaMultiReleaseUtil.findVersionSpecificFile(root, "module-info.class", LanguageLevel.HIGHEST)`，存在即拒绝。这里归档按指定上限逐版递减查，之后才用根文件。非归档只查根。与上面的 TreeMap 规则有不同的版本范围。

`LightJavaModule.moduleName(String)` 找首个 `-(\d+(\.|$))`，从匹配起点截断。将英文字母和数字以外的每一字符变点，合并连续点，再去两端点。文件重载先尝试清单。`claimedModuleName` 在 manifest 上缓存，依赖文件本身，读取失败记警告并缓存 null。轻量模块的 `equals` 用 root 相等且 manager 同一，`hashCode` 取名字和 manager。

## 工程回退和最后排序

* 按名时若索引已有命中直接结束，否则 `processJpsModules` 遍历 `ModuleManager.getModules`，每次检查取消，取 `getSourceRoots(false)` 的第一根。这个方法未收到前面的 scope。`JavaManifestUtil` 从 WorkspaceModel 当前快照按 ModuleId 找 Java 设置里的 manifestAttributes。若有尚未命中的名字，按名匹配则交付后返回，全量交付后继续下一模块。注意 144 的不匹配分支仍能到 211。
* 213 有设置属性直接到 232，否则 226 检查各生产根是否已有清单声明，存在则跳过默认名。默认名从工程模块名按上述算法计算，缓存在模块上，依赖根变动。对已交付的名字跳过，按名成功即停，全量继续。
* 多个结果先按 `scope.compare(file(m2), file(m1))` 排序。`upgradeModules` 解包 delegating scope。多候选、ModuleWithDependenciesScope、名字在 `PsiJavaModule.UPGRADEABLE` 才检查范围内 `getSourceRoots(true)` 下是否直接有 `module-info.java`。固定名单为 `java.activation`、`java.compiler`、`java.corba`、`java.transaction`、`java.xml.bind`、`java.xml.ws`、`java.xml.ws.annotation`、`jdk.internal.vm.compiler`、`jdk.xml.bind`、`jdk.xml.ws`。
* 满足时按已排序顺序遍历，162 用 `findContainingSdks`。若 SDK 项当前位于首位，197 只保留它并终止。否则 187 删除该 SDK 项。保留剩余非 SDK 项的相对顺序。复数结果仍可能歧义。

## Rust 边界

`76d1a4b` 的 `crates/java/src/index/releases.rs::module_descriptor_in` 按当前文件是否为测试分源码根，在路径索引取直接的 `module-info.java`。至少有一项且所有取到的 id 相同才返回。此处不能提供按名多索引、轻量模块、版本过滤与升级的全部信息。描述符归属、可读性、导出及冲突还需沿 `JavaPsiModuleUtil` 单独追踪。
