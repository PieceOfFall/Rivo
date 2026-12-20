# 从 Java 声明归属到模块可读图

IU-263.8311.190。`com.intellij.java.codeserver.core.JavaPsiModuleUtil` 及内部 `RequiresGraph`、`ChameleonGraph`、`UniqueBuffer`。沿 [模块名搜索](java-module-lookup.md) 和 `JavaModuleGraphHelper` 的消费者读代码。以下偏移均为对应方法内的字节位置。

## 找所属描述符

`findDescriptorByElement` 的优先级为模块本身、所在 PsiJavaFile 直接声明、文件系统项的虚拟文件、所在文件的虚拟文件，最后才对无文件的 PsiPackage 枚举 librariesScope 里的目录取首个有描述符者。传入 null 直接为 null。`findDescriptorByFile` 按 ProjectFileIndex 的 isInLibrary 分路。`findDescriptorByLibrary` 只看 CLASSES 的首个根，没有根或结果无效均为 null。

* 库路径在 `findDescriptorInLibrary` 23 取 class root。若有，39 按 HIGHEST 找多版本 `module-info.class`。找到后只在文件为 PsiJavaFile 时取模块声明。存在描述符但 PSI 不符，不会转成自动模块。46 指向 82 的缺文件分支才对归档且扩展名为 jar 的根建立轻量模块，根目录 PSI 上缓存，依赖根文件和项目根修改。只有一开始没有 class root，30 才跳到 153 走 source root，查直属 `module-info.java`。
* 非库按所属工程模块和当前文件的测试标志分开缓存，结果还需有效。两个缓存各自依赖项目根、模块修改跟踪器。`findDescriptionByModuleInner` 在常规模式先以 moduleScope 的 FilenameIndex 快查，两个文件名都没有且模型无自动模块属性才提前返回。dumb 时跳过这个早退。
* 按 SOURCE 或 TEST_SOURCE 选根，仅保留有效且不在 excludeRoots 集合内的根。查直接的 `module-info.java`。只要有结果就在 143 跳到 337，358 核对所有文件等于首项，370、388 取其 PsiJavaFile 的声明。多个不同文件或非 Java 文件给 null，均不看 manifest。
* 没有源码描述符才合并相应的资源根在前、已筛源码根在后，194 找 `META-INF/MANIFEST.MF`。恰一份或去重一份，282 用 manifest PSI 缓存读出的名字和祖父根构造轻量模块，依赖该 PSI 与项目根。名字空缺的 null 也直接返回。仅无清单或存在多个不同清单时走 289，若工程设置中有名字且存在**生产**源码根，330 取首个生产根建轻量模块，包括从测试路径进来时。
* `LightJavaModule` 的 requires、opens、uses 和 provides 为空。exports 按对象原子惰性求值，递归走根下非根目录，经目录 PSI 找包，仅收非空包名且本目录存在相同包名并有类的 PsiClassOwner。处理声明交给 `JavaResolveUtil.processJavaModuleExports`。

## 建图和遍历

`getRequiresGraph` 在 alternative resolve 时 35 走 RELIABLE_DATA_ONLY 临时建立，常规路径 53 在项目上缓存，依赖模块和根跟踪器。`buildRequiresGraph` 34 全量查模块，以名称做 MultiMap，84 跳过轻量模块作为遍历起点，95 进入 `visit`。轻量模块仍可成为依赖。

1. 每个非轻量起点先登记空邻接表。逐条 requires 取非空引用的 canonicalText。显式出现 `java.base` 就记下，哪怕后面没有候选。138 对同名集合按 project allScope 过滤，文件要非空且被包含。轻量声明取根，其他取 PSI 虚拟文件。174 逐一加边，182 有 transitive 时另记 `依赖名/声明方名` 字符串。这里同名声明可能接多条边，传递标记按名字共享。
2. 未显式要求 `java.base` 才在 222 取声明的 resolveScope，筛选后恰一个才隐式加入。此处与显式要求的范围不同。
3. `ChameleonGraph(relations, true)` 把关系提供给 getIn。110 经 GraphGenerator 生成双向图，所以 getIn(M) 是 M 要求的模块，getOut(M) 是直接读取 M 的模块。非物理声明尽可能从原 Java 文件取模块，否则原样返回。
4. `RequiresGraph.reads(source, destination)` 将两端转物理声明，22、32 查两端在图内。54 只入队目标，HashSet 去重加 ArrayDeque 先进先出。79 反向查读取者，111 与 source 相等立即成功。否则 128–154 只沿有传递标记且非自身的读取者继续。没有预设同一模块恒为 true。搜空为 false。
5. `getAllDependencies` 的 `collectDependencies` 用 getIn 前向递归。普通版本遍历所有层，不检查 transitive。`getAllTransitiveDependencies` 从第一层开始检查每条边的标记。结果集合只在发现依赖后加入，未预置起点。环中可能包含起点。
6. `processExports` 又是另一种遍历。先校验起点属于图，37 去重。起点不交付自己的导出，147 取其所有直接依赖，之后才按 187、190 检查传递边。按深度优先处理，目标列表为空或含初始使用方名字才在 124 交给处理器，非空返回值即早停。`findOrigin` 取首次匹配。`findConflict` 用包名覆盖前值，存在前值、两者不全是轻量模块且模块名不同时返回包名和两模块。
7. 单独的 `exports(source, pkg, target)` 在 source 缓存包到目标名集合，依赖所在文件。重复包后写覆盖，存在键且集合为空或含非空目标的名字才为真。

## 旁路消费者

* `findCycles` 用工程模块含测试的所有源码根逐个取非空描述符。某一模块超过两项，或恰两项但有缺虚拟文件的项，整个结果立即为空。其余用集合汇总。requires 仅 `multiResolve(true)` 唯一且目标在集合内才连边。`ChameleonGraph(relations,false)` 供 DFSTBuilder 求分量，逐分量转 LinkedHashSet。`findCycle` 取首个含当前声明的分量，未命中为空，不在此处自行删单元素。缓存同样依赖模块和根。
* `collectServiceProviders` 从已知模块的 uses 类型规范名起步。每轮全量查模块，跳过已知者。provides 接口规范名命中就把新提供者及其普通全依赖加进本轮 LinkedHashSet。下一轮只从新增模块收集 uses，到无名字或无新增为止，返回新增序列。
* `checkPackageReference` 具备包引用和所属模块才校验。解析为包时按文件测试属性取当前模块目录，并入主多版本模块的对应目录。没有目录为 PACKAGE_NOT_FOUND。opens 有任意文件即可，exports 用 `PsiUtil.isPackageEmpty` 查包名相同且至少一个类的 PsiClassOwner。满足空包判断为 PACKAGE_EMPTY，其余 VALID。

`76d1a4b` 的 `crates/classpath/src/checks/mod.rs::module_descriptor` 委托 `Snapshot::module_descriptor_in`，`in_module_source` 排除二进制并比较工程模块和源码根。它们提供文件归属的一部分，不能用工程模块可见集合替代上述三种图遍历。下一层需区分包访问、模块访问、编译选项和引用歧义。
