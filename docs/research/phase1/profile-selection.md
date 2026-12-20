# 两个 lint 工具实际读到哪份检查方案

IU-263.8311.190。`InspectionProfileManager.getInstance()` 读应用服务，传项目时委托 InspectionProjectProfileManager.getInstance(project) 读项目服务。平台注册分别是 ApplicationInspectionProfileManager、ProjectInspectionProfileManager。启用 [configurationScript 的覆盖服务](profile-script.md)时先检查外部方案。这里沿 MCP 默认收集器核对各次读取，不假定一直是同一对象。

## 一次请求与每个文件

1. `LintFilesAnalysisSupportKt.collectLintFiles` 等待索引并准备文件后，907 转项目服务类型，910 调 getCurrentProfile，1013 将该引用传入 collectLintFileResults。后续每文件的 collectLintFileResult、runLintMainPasses、runLintMainPassesLocked 接收它。这里未对 profile 内容做深拷贝。
2. `runLintMainPassesLocked` 在 103 捕获该 profile 创建 Function。`runLintMainPassesAttempt` 的嵌套 lambda 在 14 进入 InspectionProfileWrapper.runWithCustomInspectionWrapper，在此 PSI 文件的 CUSTOMIZATION_KEY 于 32 放函数，38 运行传入操作，正常 48 和异常 62 均写 null 清除。没有保存、恢复之前的用户数据值。
3. `LocalInspectionsPass.<init>` 对当时的项目服务再次 getCurrentProfile，若文件有此函数就把当时的 profile 当参数。`runLintMainPassesLocked$lambda$0` 的 4 压入局部变量 0 即**批量调用捕获的 profile**，12 取变量 1 即**本次文件构造传入的 profile**，13 转 InspectionProfileImpl，16 调 getProfileManager，22 用前者和后者的 manager 构造包装器。无定制函数时才从同一个 profile 取这两项。
4. `InspectionProfileWrapper` 的 getInspectionTool、isToolEnabled、getErrorLevel、getInspectionProfile 读 myProfile，[局部结果](local-highlight.md)内层 getProfileManager().getSeverityRegistrar() 读 myProfileManager。若期间切换方案，应以各次引用和调用位置为准。不能从只获取一次批量 profile 推出整个批次的状态被冻结。

## 项目服务

ProjectInspectionProfileManagerState 默认 PROJECT_PROFILE 为 `Project Default`，USE_PROJECT_PROFILE 为 true。`getCurrentProfile` 加对象锁，4 取开关。

* 为 false 时 10 取应用管理器。配置名非 null 则 39 按名 getProfile(name,false)，找到即用，否则在 51 读应用当前方案。这里没有把同名项目方案放在前面。
* 为 true 时 68 取项目方案名，83 在项目 SchemeManager 中查名，命中就直接返回。找不到或未给名，103、106 取全部项目方案的首项。只有列表为空才在 131、141 以 ProjectInspectionToolRegistrar 和项目 manager 建 Project Default，149、154 从应用当前方案 copyFrom，159、166 设置项目级和名称，174 加入列表。两种缺名回退都在 186 把所选项设为 current，显式关闭 notify。没有在这里把原配置名改成回退名。
* copyFrom 的 10 用源 profile.writeScheme，如果根为 component 就取子 profile，35 用目标的 readExternal 读入。两者保有各自 manager。getProfiles 会先触发 getCurrentProfile 再返回项目的全部项。另一个 `getProfile(name,boolean)` 总是先查项目，缺失才带着调用方的回退开关查应用。
* setRootProfile 根据 name 非 null 设置项目开关，只在非 null 时存名字，然后 setCurrentSchemeName(name,true)。useApplicationProfile 关闭开关并存名。setCurrentProfile 先按 SchemeManager 默认通知参数切换，再按对象存在性改开关并按需存名。
* SchemeManagerImpl.findSchemeByName 返回首个 processor.getSchemeKey(scheme) 等于所给名的对象。SchemeManagerBase.setCurrentSchemeName 先写 pending，未命中非空名时保留 pending 和原 active，后续 processPendingCurrentSchemeName 匹配后可激活。setCurrent 清 pending、设置 active、增加计数，只有 notify 且新旧对象身份不同才回调。getCurrentSchemeName 优先实际 active 键，缺失才取 pending。

## 应用服务

`ApplicationInspectionProfileManagerBase` 用目录 inspection、应用注册器和独立 manager。处理器按无扩展名文件名给 scheme key，普通方案以 data holder 构造，bundled 再套一层以刚构造的方案为 base。当前构建静态扩展表未找到 bundledInspectionProfile 的贡献，实现仍保留该加载分支。

* LOAD_PROFILES 默认为非单测。initProfiles 在开关开启时取 Kotlin lazy。初始化 lambda 在 5、14 排除单测和 headless 后才于 31 枚举 bundled EP，资源路径加 .xml。38 对两种环境均可加载普通 schemes，46 为空则 79 添加 Default。getProfiles 先初始化并返回不可改列表。
* getCurrentProfile 在 1 初始化，8 优先 active，28 其次找 Default，最后创建并加入 Default。按名 getProfile 先 findSchemeByName，失败只在允许回退时才 getCurrentProfile。`loadProfile(path)` 仅对普通文件调用加载工具，否则以整个字符串按名找且不回退。应用子类保留 IOException、JDOMException 的抛出，其他 Exception 安排异步提示后再按名查找。
* 应用服务的持久化组件为 InspectionProfileManager，editor.xml 中读写 [severity registrar](severity-registry.md)。根名没有 current 时默认 Default。应用方案切换回调异步获取焦点数据上下文，向其中可用项目发布 profileActivated，fireProfileChanged 则对已打开项目逐项通知。

## 项目配置载入、转换和失效

1. 项目组件名 InspectionProjectProfileManager，专用存储 `inspectionProfiles/profiles_settings.xml`。目录项目使用 inspectionProfiles 方案目录，isSchemeFile 明确排除该设置文件。非目录项目构造 SchemeManagerIprProvider("profile")。InspectionProfileProcessor 对未初始化方案返回 UNCHANGED，已初始化则 POSSIBLY_CHANGED。项目方案的默认判定同时要求名称为 Project Default 及摘要与构建内置默认 component 一致。
2. loadState 在 20 经 Scheme_implKt.unwrapState。目录方式取 settings 子元素，非目录方式用传入元素。若有 IPR provider 先 load 再 reload。新建默认状态，非空数据在 49 读自定义严重度，捕获 Throwable 报错，68 反序列化其他选项并替换状态。数据为空仍用新默认状态。
3. version 子元素的 value 不等于 1.0 时，寻找第一个 USE_PROJECT_LEVEL_SETTINGS 选项，为真且新状态有项目名才在 197 调用 `InspectionProfileImpl.convert`。它读 scopes 子元素，初始化工具，逐 scope 按 profile 名查方案和 name 找命名作用域。无可用作用域跳过。逐工具取键，在 192 createCopy，源 wrapper 已初始化才借临时 config 读写设置，237 用副本、来源启用状态和空 NamedScope 下的级别加到目标。复制和添加时的 Exception 记录错误。261 reduceConvertedScopes 将默认与各子状态的启用值取或，还会在子状态全部与默认 equalTo 时移除所有子作用域。
4. getState 先写可选 IPR 状态与组件设置。有子元素才追加 version=1.0，97 再写严重度，105 包装。目录方式且非空时用 state 包一层 settings，其他直接改根名 state。getStateModificationCount 相加状态、registrar 和可选 IPR provider 的修改计数。
5. initializeComponent 对目录且非测试项目在 52 加载方案，57、64 取当前方案并初始化工具。102 在项目打开后发布 profilesInitialized，并向 DependencyValidationManager 和 NamedScopeManager 注册 scope listener，刷新所有项目方案的 scopesChanged。应用 manager 在 projectOpened 另对 NamedScopeManager 注册，刷新应用方案。方案加入时，项目只通知已初始化对象，删除时清理，项目内切换同步发 profileActivated。fireProfileChanged 先调方案 profileChanged 再向项目总线发事件。
6. dispose 对常规交互式环境在应用协程域安排清理，测试或 headless 直接执行。清理项目方案和已经创建的应用 manager 里的方案。`InspectionProfileImpl.cleanup` 只操作已初始化对象，先释放 disposable，有 project 时再清理已启用工具。

## 对照

`crates/inspect/src/profile.rs` 的 Profile::read 枚举 `.idea/inspectionProfiles`，从设置的 PROJECT_PROFILE 取值，缺失默认 Project Default，用文件 stem 的下划线换成空格后与其比较。没有据此读出 USE_PROJECT_PROFILE、应用方案、加载列表首项、IPR 路径或 YAML 覆盖。scheme 载入时的命名与冲突见[方案文件](profile-load.md)，变动见[重载](profile-reload.md)。工具懒初始化和各作用域的分派需沿调用继续核对。
