# 检查方案如何建成工具表

IU-263.8311.190，InspectionProfileImpl 的字段、构造器、initialize、readExternal、addTool 和 writeScheme。与[方案载入](profile-load.md)、[包装器](profile-supplier.md)和[旧名合并](profile-merge.md)相接。方法内数字为字节码偏移。

## 初始化入口

* BASE_PROFILE 惰性创建名为 Default 的 InspectionProfileImpl。单名称构造器使用应用供应者和应用 manager，不设父方案。指定供应者和 manager 的三参重载及另带 SchemeDataHolder 的重载使用 BASE_PROFILE。还有显式传父方案的重载。待处理设置为 ConcurrentSkipListMap，已建工具为 ConcurrentCollectionFactory.createConcurrentMap()。有 holder 时初始状态 UNCHANGED。
* initInspectionTools 先读 volatile myInitialized。forceInitInspectionTools 在非单测或 INIT_INSPECTIONS 为真时允许继续。入参项目为 null 时，仅项目级 manager 提供自己的项目，在 myLock 内再查一次初始化标志。getToolsOrNull(name, project) 调的是无参 initInspectionTools，随后查短名。getTools 要求查到，否则报错。
* initialize 在 15 先清 myDataHolder 再调其 read。根是 component 时取 profile 子元素，再于 60 readExternal。先用 SmartSerializer.skipEmptySerializer 读方案属性，used_levels 交所属 manager 的[严重度表](severity-registry.md)。版本等于 1.0 时直接按 inspection_tool 的 class 保存 JDOMUtil.internElement 结果，同名后写覆盖。其他版本经 getInspectionTools(null) 遍历包装器，以首个显示名相等者的短名替换 class，null 或未匹配的不存。这一路会再调 initInspectionTools，重入时 holder 已清，不能假设总是一次平坦遍历。
* 74 优先初始化父方案。79 调 createTools，基类直接取供应者列表，此调用捕获 ProcessCanceledException 并返回，不置完成。异常范围没有覆盖整个方法，也没有把先前取走的 holder 放回。

## 每个工具如何得到初值

1. 134 逐个 addTool(project, wrapper, dependencies)。addTool 在 18 按短名查[显示键](profile-supplier.md)，取不到直接不入表。
2. 有父方案且父表有该短名，取其默认级别，否则用 DO_NOT_SHOW。83 比较两个 severity 数值，父级严格更高才选父级，同分取当前包装器默认级别。父表有该工具时 124 用父方案 isToolEnabled(key)，否则 131 用包装器默认值。162 建 ToolsImpl，总开关为 `!locked && enabled`，默认状态开关为 `enabled`。两者可不同。
3. 173 从待处理表移出精确短名。有精确元素则克隆，201 展开路径宏，213 读入 ToolsImpl。无精确元素且 228 未发现 `短名 + Merged` 标记才查 merger。258 尝试合并，取到元素时 274 展开路径宏、286 读入。路径宏服务依 manager 类型选项目或应用。
4. 在上一步允许合并、结果仍为空且方案锁定时，302 关总开关，307 未发现非默认工具再于 319 关默认开关。有合并标记会跳过整个合并与补关分支。InvalidDataException 记错，仍在 352 把已建对象放入表。没有事务式还原。
5. 初始列表遍历中，仅 local 且 154 isDynamicGroup、162 已实例化、189 父工具总开关开才在 203 读取子包装器。若任一子名已出现在**原供应列表**，整批跳过。否则先暂时解锁，在 284 逐个 addTool，为没有 merger 的子名安装 MyInspectionElementsMerger，324 恢复原锁值。这里没有单独的 finally 保证中途抛错时恢复。静态声明带此标志的有 CustomRegExpInspection、SSBasedInspection。和[脚本供应者](profile-dynamic.md)是两条路径。
6. 379 安装工具供应者监听器。新增时直接 addTool(project, wrapper, null)，删除时按短名 remove，均通知 manager。该回调未复用初始列表对动态组的展开。384 调 copyToolsConfigurations，基类为空钩子。置 myInitialized 后，原先有 holder 才在 398 updateDigest。

## 哪些状态会留下来

* writeScheme 若仍有 holder 则直接 read。否则建 profile，写 1.0 和方案字段。项目级目录工程额外包 component，name 为 InspectionProjectProfileManager。该分支直接返回，另一分支先将 mySchemeState 置为 UNCHANGED。尚未初始化时 writeExternal 克隆所有待处理设置后返回。
* 初始化后 getChangedToolNames 在无父方案时返回 null。有父方案则在锁内按**当前工具名**比较父对象和当前对象，缓存不同者。profileChanged 清此缓存并标 POSSIBLY_CHANGED。ToolsImpl.equals 先比总开关，再按包含默认项的列表长度与同序 ScopeToolState.equalTo 比较。后者比开关、级别对象身份、编辑器属性外部名及设置，未单独比 scopeName。
* ScopeToolState.areSettingsEqual 为双方各建 root。双方都未初始化则分别用包装器 writeSettings，只要有一方已初始化就对两边 getTool 后 tryWriteSettings。JDOMUtil.areElementsEqual 比较结果，WriteExternalException 记错并视为不等。比较本身可能导致实例化。
* 只有 changedToolNames 非 null 才遍历当前表与待处理表的合并名称列表，按自然顺序排列。待处理元素优先克隆。未锁定且未变化的工具尝试写合并标记。其余写 inspection_tool，WriteExternalException 记错跳过，merger 认为已合并则不重复写。最后折叠路径宏。

Rust `crates/inspect/src/profile.rs` 直接读取规则时还需分别核对父表存在、覆盖同名、锁定、标记、部分读取失败、子工具展开和设置比较导致的实例化。当前仅做代码逆向。
