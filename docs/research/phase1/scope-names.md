# 作用域名称、来源和失效

IU-263.8311.190。由[方案内的状态](profile-scopes.md)继续追 NamedScopesHolder、NamedScopeManager、DependencyValidationManagerImpl、NamedPackageSetReference 和 CustomScopesAggregator。此处数字为方法内偏移。

## 存储和优先级

* NamedScopeManager 用 `$WORKSPACE_FILE$`，先由 NamedScopesHolder.loadState 读各 scope，再由 XmlSerializer 读顺序。共享的 DependencyValidationManagerImpl 用 scopes 分拆，ScopesStateSplitter 取 scope 的 name 为子文件名，主文件名为 scope_settings。
* NamedScopesHolder.loadState 只遍历直接 scope 子元素，按 name、pattern 调 PackageSetFactory.compile。ParsingException 保留为 InvalidPackageSet，文本保留而 contains 总是 false。更新数组后通知监听器。getScopes() 的列表为预定义在前再追加可编辑项。**按名查找的优先级相反**，null 名立即返回 null，先查可编辑数组中首个 scopeId 相等项，才问预定义项。显示文字不参与 ID 比较。
* 共享管理器 loadState 还按本地 myOrder 中两个 ID 的 indexOf 之差排序，同名判等，未列出取 -1。重新设置 scopes。匿名项按 unnamed_scope 的 value 同时作键和待编译表达式，解析失败直接略过。读依赖规则后替换状态。显式 setScopes 还按入参 ID 顺序重建本地 myOrder。
* 项目方案 ProjectInspectionProfileManager.getScopesManager 返回共享管理器。其私有 getScope 在 11 先走上述可编辑和预定义查找。没找到在 20 查匿名表，命中构造 NamedScope.UnnamedScope。仍空且 54、57 与 `Project` 相等才在 64、67 按父类路径查 `All`，不再次查匿名表。
* 首读 ToolsImpl.readExternal 会缓存找到的对象。ScopeToolState 尚无对象或 scopesChanged 后，采用静态 NamedScopesHolder.getScope，先本地 NamedScopeManager 再共享 DependencyValidationManager，首个非空即停。这里和项目初读的入口有别。NamedScope 基类未按 ID 重写 equals，调用方另有按字符串比 ID 的重载。
* 在表达式里，NamedPackageSetReference 去掉前缀 `$`。holder 为空返回 false，先用传来的 holder 查名。仅 holder 是 NamedScopeManager 且未查到时，转共享管理器再查并以其继续匹配。没有从共享反查本地的对称路径。未解析或值为空不匹配。遇 PackageSetBase 用 VirtualFile 重入，其他通过 PsiManager.findFile 取得 PSI。此方法内没有递归引用的 visited 集合。检查方案的 contains 传的是共享 manager。

## 预定义来源

DependencyValidationManagerImpl.getPredefinedScope 顺序遍历项目 customScopesProvider，在 59 对 CustomScopesProviderEx 调 getCustomScope，其他在 67、72 按过滤列表比较 scopeId，首项即停。默认 getCustomScope 也走过滤列表。CustomScopesFilter 中任意 excludeScope 为真就剔除，同版静态 XML 没找到该过滤扩展的实现。CustomScopesAggregator 枚举的是 getFilteredScopes，经 LinkedHashSet 去重，遇 null 项抛插件错误。设置界面的 isVetoed 另行处理。下表列本版六个 provider 声明，是否装载由运行配置决定。

| 提供器 | 具体条件 |
|---|---|
| DefaultScopesProvider | Project Files、All、Non-Project Files、Scratches and Consoles。All 的集合直接为真。Project Files 对 ScratchUtil.isScratch 为真，其他要求项目已初始化且索引 isInContent。ScratchUtil 要求 RootType 存在且非隐藏。Scratches and Consoles 还要求根类型未 ignore 该项目文件。Non-Project Files 排除 NonPhysicalFileSystem、scratch，再对 ProjectScope.getProjectScope 的 contains 取反。后者经 ProjectScopeImpl 对 ProjectAwareVirtualFile 直接 isInProject，否则 FileIndexFacade.isInProjectScope。 |
| PackagesScopesProvider | Production 要有已初始化的文件索引、isInSource、非 isInLibrary、非 TestSourcesFilter.isTestSources。Tests 仅问最后一项是否为真。二者没有穷尽所有文件。 |
| OpenFilesScope.Provider | Open Files 先排除已销毁项目，再由 FileEditorManager.isFileOpen 判断。 |
| ChangeListsScopesProvider | 枚举要求实际项目和激活的 VCS。All Changed Files 问 ChangeListManager.isFileAffected。ChangesUtil.hasMeaningfulChangelists 为真才枚举具体列表，文件关联任一列表名相同即中。按名查要求实际项目，直接处理 All Changed Files 或有意义的 findChangeList，未重复枚举时的 hasActiveVcss 判断。 |
| AirMarkdownScopeProvider | air.markdown 用无模块限制的 FilePatternPackageSet，模式 `*.md`。 |
| GitIgnoreScopeProvider | 枚举为空，按精确名 gitignore 可创建作用域。创建时取各 Git 仓库的 ignoredFilesHolder，匹配时任一 holder.containsFile(VcsUtil.getFilePath(file)) 即中。 |

TestSourcesFilter 依次询问扩展，首个 true 结束。同版声明中 ProjectRootTestSourcesFilter 在阻塞读动作里用 ProjectFileIndex.isInTestSourceContent。JsTestSourcesFilter 走 JsTestFileUtilsKt.tryIsTestFile，先要求有效、非目录、本地文件系统。查得的 PSI 必须是 JSFile，isNamedAsTest 直接成立，之后只接收 JSFileBaseImpl，有缓存数据则返回 mayHaveTests，无则取文件上缓存的判断值，缺失给 false。这里没有调用同类里带 1 MiB 门槛的完整 isEligibleTestFile。

## 状态变化

NamedScopesHolder 的监听器是复制写入列表，绑定 parent disposable。共享管理器监听本地变化。自身 fireScopeListeners 也在父类通知后调 reloadScopes。该方法通过 UIUtil.invokeLaterIfNeeded 再查项目存活，按共享、本地顺序重取作用域与 holder 对，重建高亮用的 ScopePairs，经写出和重读恢复规则。这个列表的顺序和上面的按名解析不同。

PackageSetFactoryImpl 监听解析扩展。增加时对打开项目的两种 holder 请求状态重载并通知监听器。删除时只比较各作用域**顶层值**的类加载器和被移除插件的类加载器。一致则保留 ID、显示名、表达式文本和预定义标志，替换成 InvalidPackageSet，有变化才 setScopes。这里未递归改写组合表达式的每个子节点。

`crates/inspect/src/profile.rs` 的按短名表还需要独立表达 scopeId、对象来源、引用的 holder、插件扩展和缓存失效。具体集合的解析和匹配分开核对。
