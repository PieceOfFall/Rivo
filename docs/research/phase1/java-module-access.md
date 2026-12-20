# Java 模块引用与访问检查

IU-263.8311.190。上游为 [模块查询](java-module-lookup.md)、[描述符和可读图](java-module-graph.md)。涉及 `PsiJavaModuleReferenceImpl`、`JavaPsiModuleUtil.Helper`、`JpmsModuleInfo`、`JpmsModuleAccessInfo`。下列数字为方法内 JVM 偏移，空问题表示本检查放行。

## 引用与目标集合

* `PsiJavaModuleReferenceElementImpl` 将非注释非空白直接子节点文本相连。普通文件中父为模块声明时 `getReference` 为空，JavaDummyHolder 例外。其他情形缓存对象依赖引用元素本身。范围覆盖元素全长，非软引用。`multiResolve` 调 [ResolveCache](resolve-cache.md)，传 false 和原 incompleteCode。
* `Resolver.resolve` 遇到当前 Java 文件自己声明同名模块，94 直接交唯一声明。否则 incompleteCode 或父为 PsiPackageAccessibilityStatement 时 134 取 allScope，其余 142 用文件 resolveScope。158 取 `findModules`，每个按返回顺序包装为 PsiElementResolveResult。无项 250 取 EMPTY_ARRAY。
* `JavaPsiModuleUtil.Helper.isAccessible(pkg,file,place)` 先取使用处的原文件。缺文件直接放行。53 取 `findTargetModuleInfos`，null 放行，67 空表拒绝，84 存在任意候选使 `accessAt(useFile).checkAccess(useFile,EXPORT)` 无问题即成功。模块重载以空包名包目标模块，62 调 `checkModuleAccess(place)`。
* `JpmsModuleInfo.Companion.findTargetModuleInfos` 在模块特性不可用、使用方是库源码时给 null。若目标虚拟文件在项目内，107、130 直接给单个文件目标。否则使用文件无虚拟文件、找不到目标包或使用工程模块均为 null。按使用文件测试标志取含依赖及库的 scope。206 取包目录，逐目录按原顺序构造目标。有包无目录时再查 252 的文件，文件数为零给空表，有文件给 null。文件目标惰性查工程模块和描述符。
* `TargetModuleInfo.accessAt` 先取使用方描述符，轻量模块作为 null 对待，名字缺省为 `ALL-UNNAMED`，工程模块独立惰性解析。目标侧保留轻量身份。`WhenMappings` 9–15 把 READ 映到 1，23–29 把 EXPORT 映到 2。`isAccessible(mode)` 33 走两端非空且 `JavaPsiModuleUtil.reads`，40 走 `isExported`。后者缺目标为 false，非物理目标放行，物理目标要求声明导出或编译选项额外导出。

## 包访问 checkAccess 的判定顺序

1. 目标有描述符且等于使用方，立即通过。若使用方无描述符，目标没有所在虚拟文件、无当前工程模块、目标文件不在 SDK 中任一成立均通过。其余先在 126 按所传模式查 JDK，再查 147 的附加模块和可升级替代。三者都不行，184 返回 PACKAGE_NOT_IN_GRAPH。
2. 目标非轻量时，212 查向当前模块的导出。若未导出，254 查附加导出，再按当前文件源码根查 281 的 patch。缺当前工程模块或这些条件都失败，按使用方有无描述符返回 FROM_NAMED 或 FROM_UNNAMED。这个显式导出检查位于模式分派之前。
3. 使用方有描述符、目标非 `java.base` 时，333 按传入模式检查，348 再查附加读取。都失败按目标模块名是否合法给 PACKAGE_DOES_NOT_READ 或 PACKAGE_BAD_NAME。即使上一步通过 patch 也仍能进入此步。
4. 目标没有描述符时，使用方也没有则通过。使用方有描述符时，409 从目标工程模块名生成自动名，按该模块 scope 调单数 `findModule`。找不到 434 即 TO_UNNAMED。若找到则 455 按模式检查，470 以 null 目标查附加读取，491 以目标为主模块、使用方为附加模块查多版本关系。都失败才在 497 返回 TO_UNNAMED。

## 模块访问 checkModuleAccess 的差异

同一描述符仍先放行。无名使用方在 92 还可以取轻量目标的根。无来源文件或无工程模块通过。非 SDK 目标在 148 查使用方含依赖和库的 scope，缺失给 JPS_DEPENDENCY_PROBLEM。SDK 目标走 READ 和附加模块，失败为 NOT_IN_GRAPH。这里不查包升级或定向导出。有名使用方对非 `java.base` 目标在 220 查 reads，235 查附加读取，失败给 DOES_NOT_READ 或 BAD_NAME。目标无描述符且当前有名时，只有自动名真的找到、读取失败、附加读取和多版本关系均失败才给 TO_UNNAMED。没有找到自动模块在此方法可通过。

## SDK 与编译参数

* `accessibleFromJdkModules` 要求当前工程模块和目标描述符。`java.base` 直接通过。`isJdkModule` 把 SDK home 和模块文件尽量转本地文件，两个路径具备时检查前者是后者祖先，缺路径时才看 `java.`、`jdk.` 名字前缀。之后还要满足 `!doNotResolveByDefault()`。
* AUTO_ROOT_MODULES 特性起始 JDK 11，可用时只需目标具有至少一条无目标限制的导出。否则以 RELIABLE_DATA_ONLY 在 moduleWithLibrariesScope 查唯一 `java.se`。未找到时这里的候选谓词为真。找到时非 `java.` 前缀且有不限定导出可直接满足，或把当前模块换成 java.se、保留当前名字与工程模块，按所传模式检查。
* `hasUpgrade` 仅适用于 [UPGRADEABLE 名单](java-module-lookup.md)。按使用文件是否测试查含依赖及库的包目录，有任一目录不属于 SDK 即可。
* `JavaCompilerConfigurationProxy` 只用首个扩展，缺扩展给空表。JavaPlugin.xml 指向 `JavaCompilerConfiguration`，到 `CompilerConfigurationImpl.getAdditionalOptions(module)`。32 以工程模块名取 override，未配置才用全局字符串。设置不存在或空白给空表，49 交 ParametersListUtil.parse。`optionValues` 接受独立参数名后接值或 `名字=非空值`，重复独立名字维持等待状态，独立名字后的下一个非同名参数作为值，空字符串丢弃。

| 选项 | 实际消费 |
|---|---|
| `--add-modules` | 每个值按逗号展开，逐项精确比较目标名、ALL-SYSTEM、ALL-MODULE-PATH |
| `--add-exports` | 先匹配 `目标名/包名=` 前缀，再把余串按逗号展开，精确包含使用名 |
| `--patch-module` | 只匹配 `目标名=`，余串按 File.pathSeparator 切分。转系统无关路径后与当前文件 source root 用 VfsUtilCore.pathEqualsTo 比较 |
| `--add-reads` | 用使用声明找工程模块。138 先按逗号切值，对每段 257 再按等号切分，274、285 还有原段首尾字符读取，302、315 读切分列表的 0 和 1，核对出发名和目标名。ALL-UNNAMED 包含 null 与轻量目标。这里没有逐段长度保护，不能假设后续没有等号的分段会自动继承前一段出发名 |

`--add-opens` 存在常量，以上两条检查路径未见把它作为 add-exports 消费。参数拆分异常能否在更上层被拦截要按具体调用者判断。

## Rust 对应

`76d1a4b` 中 `crates/syntax/src/model.rs::JavaModule` 只有 name、exports 包名集合和 services。`crates/syntax/src/java.rs` 在 exports_module_directive 只取 package，`crates/inspect/src/style/visibility.rs::module_api` 在成员和包含类可见性检查后查包名是否存在。该数据不足以还原定向导出的接受者、同包后写覆盖、requires 边和上述模式差异。此处为静态结构差异，尚未对任何请求断言触发。
