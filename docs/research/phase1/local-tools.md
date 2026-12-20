# 两个检查入口怎样选择局部检查

IU-263.8311.190。get_file_problems 和 lint_files 经[主检查工厂](main-passes.md)使用 LocalInspectionsPassFactory.createMainHighlightingPass。ID 7，限制范围取文件的 PSI 文本范围，优先范围为 EMPTY_RANGE，忽略被抑制的项、检查注入 PSI，使用 HighlightInfoUpdater.EMPTY。没有调用编辑器路径的 FileStatusMap 或 visibleRange。工厂和 pass 的 isDumbAware 读 ide.dumb.aware.inspections，intellij.platform.ide.core.impl.xml 缺省 true。具体工具还有独立的可用性判断。

## 先从 [当前方案](profile-selection.md) 取候选

LocalInspectionsPass 构造断言物理文件，取 ProjectInspectionProfileManager.getInstance(project).getCurrentProfile()。InspectionProfileWrapper.getCustomInspectionProfileWrapper 从当前 PSI 文件的 CUSTOMIZATION_KEY 读函数，有则对该 profile 应用，否则直接包装。getInspectionTools 先调用包装器内部 profile.getInspectionTools(file)。调试日志打开才检查重复工具，checkInspectionsDuplicates 用 runDuplicateCheck 与 alreadyChecked 控制，碰到重复记录错误，未对返回列表执行 distinct。

ProjectTypeService.getProjectTypeIds 取 getProjectTypes 结果的 ID 集合。空工程、默认工程或无 ProjectTypesProvider 扩展返回空。其余通过同步执行的 nonBlocking 读动作，在 dumb 时给空列表，其他按扩展顺序展开 inferProjectTypes。缓存依赖 ProjectRootManager 和 DumbService。这里没有调用优先读持久单值的 getProjectType。对[注册表](inspection-registry.md)中的 2252 条 localInspection 和 56 条 globalInspection 描述做属性扫描，未发现直接指定 projectType 的项。还要区分动态注册和 XML 声明。

## 第一轮按顺序保留

下表为 LocalInspectionsPass.getInspectionTools 的 JVM 方法内位置。遍历不改变保留下来的相对顺序。

| 偏移 | 处理 |
|---|---|
| 93、105 | 逐项查取消。单元测试模式跳过项目类型过滤。其他情况无 EP 或 EP.projectType 为 null 即通过，否则项目类型集合必须包含此项 |
| 116、128、147、150 | getDisplayKey 按短名找 HighlightDisplayKey，非空时可复用。包装器须对该文件启用工具，getErrorLevel 不等于 DO_NOT_SHOW。这一步未与 MCP 的 warning 或 error 最低级别比较 |
| 164、186 | 保留局部包装器。全局包装器取实际工具的 getSharedLocalInspectionTool，为 null 则跳过。否则新建 LocalInspectionToolWrapper，匿名类重写显示名和语言，取外层全局包装器的值。这里不运行全局引用图 |
| 201、213 | 语言为 null 通过。非 null 必须能由 Language.findLanguageByID 在注册 ID 表查到。Language.ANY 的实际注册 ID 是空串。不能将字面 `any` 的后续特殊处理提前到此处 |
| 226–264 | 只有忽略抑制、工具适用于文件主语言且 isSuppressedFor(file) 为真时才跳过。工具不匹配该主语言仍可留下。此判断内 IndexNotReadyException 在 272 回到下一工具 |
| 278 | 加到 enabled 列表 |

InspectionToolWrapper.isApplicable(Language) 对 null、空白、`any` 直接 true。其他首次调用用 ToolLanguageUtil.getAllMatchingLanguages 缓存 ID 集合。元语言展开其匹配语言，普通语言取自身，applyToDialects 为真时再加各自的传递方言。找不到注册语言时这个方法自身退为单 ID 集合。EP 的 applyToDialects 缺省 true，无 EP 的包装器返回 false。LocalInspectionToolWrapper.runForWholeFile 有 EP 取其布尔字段，缺省 false，无 EP 才问工具对象。

## 范围和语言过滤

InspectionRunner.inspect 在 42 先检查文件，要求后台读权限、存在 HighlightingLevelManager、shouldInspect 为真且非仅 essential 模式。否则空结果。96 对通过同一检查的各根做 Divider 分区，inside 逐根拼接，outside 对每根先拼 outside 再拼 parents。167 按两表取节点语言 ID。原候选中只要存在 runForWholeFile，217 用整文件范围和原优先范围再分一次，254 再取 ID。主检查两个限制范围相同，仍保留两个来源。

InspectionEngine.calcElementDialectIds 遍历 inside、outside。每个节点先加入语言本身，首次遇到的语言再把全部传递方言加入结果和已处理集合。282 调 filterToolsApplicableByLanguage。lambda 后缀 0 在 9–28 放过 null、空白和 `any`。其余以 applyToDialects 选两个 Map 之一，69 用**语言 ID**做 computeIfAbsent 的键。计算时才根据首个同键工具的 runForWholeFile 选两种元素集合之一。不能在解释增量分区时假设两种范围各有一份缓存。

ToolLanguageUtil.isToolLanguageOneOf 先检查工具语言 ID 是否直接在集合，缺失才找注册语言。注册失败返回 false。元语言任意一个匹配语言符合即可。existsDialectOneOf 先查语言本身，允许方言才继续查传递方言。注意元素侧已扩展过一次。UAST 语言来源见[元语言](injection-performers.md)。

原始声明中局部 JAVA 有 913 项，其中 12 项声明整文件。UAST 有 171 项，其中 1 项声明整文件，另 1 项 SpringSecurityMethodCallsInspection 关闭 applyToDialects。空语言 ID 有 25 项，其中 2 项整文件。全局 JAVA、UAST 和空语言 ID 分别为 30、4、6 项。上述数字均在配置、全局工具转局部及实际启用判断之前。

## 第二次文件判断

collectInformationWithProgress 的 52–67 计算 indexable。非本地文件直接视为可索引，本地文件问 WorkspaceFileIndex.isIndexable。92 建 DumbToolWrapperCondition。即使包装器列表为空也已执行这一步。列表非空才在 203 经 ManagedHighlighterRecycler 的 LIP 分支运行，EMPTY updater 不进 HighlightInfoUpdaterImpl 的无效 PSI 回收分支。

交给 InspectionRunner 的谓词在 lambda$collectInformationWithProgress$4 的 2 检查 dumb 条件。非 dumb 且文件可索引直接通过。否则取工具，25 检查 DumbService.isDumbAware，失败记录其短名到 inactiveIds。谓词通过后 19 再调 isSuppressedFor，取 LocalInspectionsPass.getFile()，没有先判断工具是否适用于主语言。此处也没有第一轮局部 catch。这个谓词被传给注入检查和冗余抑制检查，须按各自的调用位置判断。

Rust 对照 `76d1a4b` 的 `crates/inspect/src/lib.rs` 中 Analyzer::check、`crates/inspect/src/profile.rs` 中 Profile::level 和 `crates/inspect/src/suppression.rs` 的 suppressed。级别、抑制范围和文件分析存在独立入口。未见以 profile 包装器候选表、语言集合及可索引状态顺序创建会话的同一链路。还需追 profile 选择、文件自定义、注入谓词和工具自己的 isAvailableForFile。
