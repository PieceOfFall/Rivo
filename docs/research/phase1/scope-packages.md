# 包作用域依赖哪个根

IU-263.8311.190，PatternPackageSet、ProjectFileIndexImpl、ProjectFileIndexFacade、WorkspaceFileIndexImpl、ProjectPackageIndexImpl 与 WorkspaceFileIndexDataImpl。[表达式入口](scope-parser.md)先确定枚举，[路径规则](scope-paths.md)提供模块和库名匹配。

## 选择文件

PatternPackageSet.matchesScope 在 26 先求 isInSourceContent，40 的 tableswitch 根据 Scope.ordinal 分派。分支代码的排列和枚举顺序有别。

| 枚举 | 偏移 | 需要同时满足的条件 |
|---|---:|---|
| SOURCE | 113 | isInSourceContent、TestSourcesFilter 为假、matchesModule |
| TEST | 173 | isInSourceContent、TestSourcesFilter 为真、matchesModule |
| LIBRARY | 143 | isInLibrary、matchesLibrary |
| PROBLEM | 203 | isInSourceContent、[WolfTheProblemSolver 已存问题](scope-problems.md)、matchesModule |
| ANY | 86 | isInContent、matchesModule |

不要把 src 和 test 前缀直接等同于[预定义的 Production 和 Tests](scope-names.md)。下表中 honorExclusion 均为真，按 getFileInfo 其余六个参数顺序记为内容、不可索引内容、外部、外部源码、不可索引外部、自定义。六位分别表示每个参数是否为 true。

| ProjectFileIndexImpl 方法 | 六位 | 额外要求 |
|---|---|---|
| isInContent | 110000 | 经 WorkspaceFileIndexImpl.isInContent 取任一集合 |
| isInSourceContent | 110000 | ModuleSourceRootData |
| isInTestSourceContent | 110000 | 首个匹配 ModuleSourceRootData 的 kind 为 TEST_CONTENT |
| isInSource | 110100 | ModuleOrLibrarySourceRootData |
| isInLibrary | 001110 | 任一匹配集合 |
| isInLibraryClasses | 001000 | 任一匹配集合 |
| isInLibrarySource | 000100 | 任一匹配集合 |

WorkspaceFileIndexImpl.findFileSet 在单集合时取该集合，多集合时调 find(null)，无集合返回 null。特别地，Non-Project Files 还依赖 ProjectScopeImpl。服务绑定的 ProjectFileIndexFacade.isInProjectScope 使用 111010，NonWorkspace 返回 false。否则没有 EXTERNAL 或 EXTERNAL_NON_INDEXABLE 时返回 true，存在这两类之一时再问 isInSourceContent。不能直接套用抽象层默认实现。

## 从目录求包

* matchesScope 失败立即 false。模式为 null 直接 true。其他调用 PackageIndex.getInstance(project).getPackageName(file)。JavaIndexingPlugin.xml 注册 ProjectPackageIndexImpl，其重写直接取工作区文件索引 getPackageName，WorkspaceFileIndexImpl 进一步交给 getMainIndexData()。不通过 Java 文件中声明的 package 语句重建范围。
* WorkspaceFileIndexDataImpl.getPackageName 的 45 取文件信息，honorExclusion 和后六个参数全 true。单集合要求 JvmPackageRootDataInternal。多集合先在 126 找此类型且 packageMatchesDirectory 为真者，再于 144 回退到 MultipleWorkspaceFileSets.find(JvmPackageRootDataInternal.class)。没有可用数据返回 null。
* 185 取 packagePrefix。若集合的根不是目录，直接交前缀。否则 212 要求 packageMatchesDirectory，文件用父目录，目录用自己。无法按目录处理返回 null。270 调 correctRoot，275 使用点作为相对路径分隔符。到这里若相对路径不存在，283–310 抛 IllegalStateException。前缀为空返回相对包名，相对包名为空返回前缀，否则中间加点。
* correctRoot 对非 ArchiveFileType 保持原根。归档从当前目录往根走，若某一级名字用 toIntOrNull 得到至少 9，父名 versions，祖父名 META-INF，且祖父的父级就是归档根，用这一级作为相对路径起点。这段不按当前 SDK 挑具体版本，它处理的是已经选中的文件。
* 最后 PatternPackageSet.getPackageName 调 StringUtil.getQualifiedName(包名, file.getNameWithoutExtension())。工作区包名为 null 时直接不匹配，否则用点作分隔符生成的正则做完整匹配。

这条路径要求 `crates/inspect/src/profile.rs` 消费[项目根和上下文](context-selection.md)而非只依赖语法包名。工作区集合形成、排除和变更时的重建仍须结合索引代码继续核对。
