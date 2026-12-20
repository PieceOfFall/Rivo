# 文件作用域如何匹配路径

IU-263.8311.190。由[表达式解析](scope-parser.md)创建 FilePatternPackageSet、ProjectPathPatternPackageSet、PatternPackageSet 或 DataSourcePackageSet。核对反编译并以 FilePatternPackageSet.convertToRegexp 的字节偏移校验星号和分隔符。

## 通配符

convertToRegexp 逐个 Java char 扫描，保留两个独立的待处理标志。文件前缀和 projectPath 的分隔符为斜线，包表达式用点。最后均按 Pattern.matcher(...).matches() 匹配完整文本。

1. 当前字符不是分隔符且有待处理的分隔符时，47、53 输出反斜线和分隔符，清标志。当前字符不是星号且有待处理星号时，73 输出 `.*` 并清标志。
2. 第一个星号先挂起。同一对的第二个星号在 101–112 输出排除该分隔符的零到多字符类并清标志。输入结束时挂起的单星号也在 203–214 输出该字符类。因此**单星号后面还有非星号时**可以跨分隔符，双星号和尾部单星号受分隔符约束。
3. 第一个分隔符先挂起，第二个在 134–154 输出一个转义分隔符，再追加可选的“任意串加分隔符”组。末尾单个挂起的分隔符没有对应的收尾输出。
4. 其他字符中只对点额外加反斜线，随后追加原字符。不能直接套通常的文件 glob。

## 模块和库

PatternBasedPackageSet 对空或 null 模块不建模式。`group:` 前缀从第 6 个索引起到下个冒号或末尾编译为组模式，若还有非空尾部就单独编译为模块模式。其他文本全部作模块模式。空格、字母、数字和下划线原样保留，星号变 `.*`，其他字符逐个反斜线转义。

matchesModule 查 fileIndex.getModuleForFile。模块名完整命中即可成功，否则有组模式时查 ModuleManager.getModuleGroupPath，**任意一个节点**完整命中也成功。二者都未设时即使查不到模块也为真。matchesLibrary 只收模块模式，null 立即成功。逐个遍历 order entry，LibraryOrderEntry 先用 libraryName，仅为 null 才取 presentableName 的 File.getName()。JdkOrderEntry 只用非 null 的 jdkName。任一完整命中即停，其他类型忽略。

## file 和 ext

* contains 先 fileMatcher，再分别对**原文件**调 matchesModule 或 matchesLibrary。fileMatcher 自己把 VirtualFileWindow 换成 delegate。file 要求 isInContent 为真，ext 要求为假。两者都以 useFQName=true 求路径，holder 可用时以其缓存的 projectBaseDir 为准，否则用项目基目录。
* getRelativePath 有内容根时先取斜线相对路径。失败且文件系统不同时，尝试父目录相对路径加斜线和文件名。仍失败返回 null，不继续查其他根。无内容根但能找到模块，若基目录是祖先则取项目相对路径，该调用保留首段，否则取完整虚拟路径。
* 无模块时取 workspace content file set 根。`psi.scope.file.pattern.outermost.content.root` 缺省 true，逐次查当前根父目录的根，仅当外层仍存在且是当前根祖先才上移。得到根就取相对路径。无根且 isInLibrary，从文件向上连续收集仍在库内的名字，反转、丢第一段再用斜线连起来。无根且不在库内时为空串。
* null 路径记错。空白路径且不等于项目基目录就失败。目录在匹配前加尾斜线。ext 并不额外要求 isInLibrary，路径分支和库模式另有影响。

## projectPath 和 ds

ProjectPathPatternPackageSet 在编译前 trimStart 一个前导斜线。contains 对 VirtualFileWindow 解包，BaseProjectDirectoriesImpl.getBaseDirectoryFor 从该文件本身向上查第一个属于基目录集合的节点。集合来自 ProjectRootEntity 的根和指向目录的 ContentRootEntity，由 VirtualFilePrefixTree 的根集合发布，工作区增删时更新。找不到基目录或相对路径均失败，目录补尾斜线再匹配。这里没有 file 与 ext 的内容区内外条件。

DataSourcePackageSet 在线程本地保存一组弱项目引用和数据源 ID 数组。项目身份相同直接复用，否则按同名从 DbPsiFacade.getDataSources 取全部非 null uniqueId。空数组直接 false。DatabaseElementVirtualFileImpl 直接取 dataSourceId，其他先用 DbVFSUtils.getDataSourceId，null 才用 DbSrcUtilsCore.getDataSource。数组包含该值才成功。createCopy 返回自身。

Rust `crates/inspect/src/profile.rs` 读取检查级别时未实现这条集合计算。文件作用域里用到的工程索引还涉及[根与顺序](root-ranking.md)及[文件上下文](context-selection.md)。
