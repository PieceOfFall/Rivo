# 文件代码样式如何到达签名

IU-263.8311.190，接[文档签名的 getIndent](javadoc-signatures.md)。REA 取 CodeStyle、CodeStyleSettings、ProjectCodeStyleSettingsManager、CodeStyleCachingServiceImpl、CodeStyleCachedValueProvider 及内部 AsyncComputation、TransientCodeStyleSettings 等类。下文的异步条件取自目标代码，不能据此推定某次请求已经等到后台结果。

## 先选设置对象

`CodeStyle.getIndentSize(file)` 最终读 INDENT_SIZE。`getSettings(PsiFile)` 在 17 查局部设置，再查临时设置，生产模式用后者会记警告。都没有才在读操作内通过 InjectedLanguageManager 取顶层文件，缺失用输入。98 调 getSettingsPsi，仅接受本地文件系统虚拟文件，否则沿 PsiFileFactory.ORIGINAL_FILE 用户数据继续。缺文件用项目设置，有文件在 135 先试文件缓存，结果空也用项目设置。计算缩进选项时仍传原先的 PsiFile。

intellij.platform.codeStyle.xml 注册 ProjectCodeStyleSettingsManager。Project 项初建后从 codeStyles 持久化设置读 code_scheme，按名称保存。未加载则查旧管理器状态，否则复制应用级默认项和两项选择配置。CodeStyleSettingsManager.getCurrentSettings 优先局部、临时，USE_PER_PROJECT_SETTINGS 为真且主项目方案存在才用它。否则由 intellij.platform.lang.impl.xml 的 PersistableCodeStyleSchemes 按首选方案名、当前方案、默认方案依次回退。CommonCodeStyleSettings.IndentOptions 初始普通缩进 4、续行 8、制表宽度 4、不用制表符。JavaLanguageCodeStyleSettingsProvider.customizeDefaults 只改文档行注释偏好。CodeStyleSettings 初始开启 AUTODETECT_INDENTS，文件结果还取决于后续覆盖。

## 文件级缓存

intellij.platform.codeStyle.impl.xml 绑定 CodeStyleCachingServiceImpl。getOrCreateCachedValueProvider 持 CACHE_LOCK，16 按 VirtualFile URL 取键，22 刷新访问时间并重新入优先队列。没有 FileData、64 软引用失效、83 提供器过期、普通 VirtualFileGetter 的文件不再 equals 输入时，137 重建。LightVirtualFile 复制内容、修改戳并保留父目录，其他持对应文件。194 建提供器，213 放回 FileData。

* createFileData 替换旧项先从表和队列去旧值。新键且满时 85 淘汰最早访问项。默认项目不插入。容量为 Registry 的 code.style.cache.maximum.size 且至少为 1，代码缺键回退 100，intellij.platform.ide.core.impl.xml 声明默认 250。动态插件加载、卸载和服务清理会取消仍可取得的计算并清空表与队列。
* `CodeStyleCachedValueProvider.tryGetSettings` 在 4 尝试锁，失败立即给 null，成功在 28 经 CachedValuesManager 读取。compute 在 7 取 currentResult，ProcessCanceledException 时 19 重置计算并以 EVER_CHANGED 依赖返回空值。普通结果依赖设置修改跟踪器，临时副本使用自己的依赖表。都再加计算 tracker 与文件有效性计数（有效 0、无效 1）。
* AsyncComputation 初始 currentResult 是管理器的当前设置。getCurrentResult 用原子布尔保证一次启动，随后返回当时结果。start 在 5、14、23、32 判定界面线程或持写权限，且非单元测试、非 headless 才在 162 异步启动读操作。其余 231 同步阻塞读。252 或 338 分别直接或调度完成通知。因此读取方可能只得到初始项目值。
* computeSettings 缺有效 PSI 就取消并清空 currentResult。否则 42 加锁。91 用 fileCodeStyleProvider 的首个可用值再回退管理器。发行包只找到 SqlCodeStyleProvider，限 SQL 语言和方言。100 记下修改计数，111 排除临时设置。其余在 133 复制文件设置，145 先应用全量重排可用的缩进提供器，再按扩展顺序 284 调修改器。返回真或 294 已经设置 modifier 都会选中副本，只有 360 检测到 modifier 才提前停止。结果对象改变时 438 增加 tracker，445 再查缓存。
* notifyCachedValueComputed 发现项目修改计数变大且未处于重启中时再次 start。其他情况下执行已排队回调。成功、项目有效、未触发高淘汰保护且注册开关打开才发文件设置更新事件，结束后 reset 清空回调与活动标志。两个事件开关默认均真。
* TooFrequentCodeStyleComputationWatcher 在满容量插入前用 100 个时间差的滚动均值估计每秒淘汰数，初始时间差为阈值对应间隔的十倍。发行包默认严格超过每秒 250 且持续严格超过 10000 毫秒才阻断跟踪并抑制上述事件。低于或等于频率阈值、容量不足时重置尚未触发的跟踪。这不会直接清空文件样式。

## 再选缩进选项

TransientCodeStyleSettings 复制基础设置并依赖其修改跟踪器。applyIndentOptionsFromProviders 用虚拟文件用户数据防重入，在 finally 清除。只调用 useOnFullReformat 为真的提供器，逐项将不同对象的非空结果复制到文件类型选项，不在首个成功时停。此副本实际查询时，**只有** modifier 非空且接受文件缩进提供器才回到下述通用路径。否则有效文件直接查文件类型，无效给 OTHER_INDENT_OPTIONS。

1. 普通 CodeStyleSettings 对无虚拟文件按文件类型选，空 PsiFile 给 OTHER。存在虚拟文件则在 ProjectLocator.withPreferredProject 内调用五参数重载，传 null 范围、ignoreDocOptions 为假、无回调。
2. 22 取已缓存文档。文档为空或给定范围精确等于全文才算完整重排。这里范围为空，已有文档就不是完整重排。非完整且允许文档选项时 60 读 INDENT_OPTIONS_KEY，有值立即返回，这个读取点不校验时间戳。
3. 112 依注册顺序枚举 fileIndentOptionsProvider，148 用非完整重排或 useOnFullReformat 为真筛选。159 第一个非空值胜出，188 在结果上记提供器。全部未命中 233 试 LanguageUtil.getLanguageForPsi 的语言选项，260 用文件类型。文件类型路径先查语言通用设置，再延迟加载附加文件类型选项，仍无则 OTHER。
4. CodeStyleSettingsModifier 默认实现只在 modifySettings 成功时设 modifier，默认不允许再读文件提供器。DetectableIndentSettingsModifier 排最后，启用且文件适用时直接设自己，虽然 modifySettings 返回假仍触发上述选择，并允许后续文件提供器。EditorConfig 与 Prettier 的覆盖条件需单独保留。

Rivo 的 `crates/java/src/navigation/java_doc/indent.rs` 先查当前 Doc 的缓存和 EditorConfig，再用源码缩进检测，未在该链看到应用、项目、文件和文档四层设置的同构切换。自动检测的行选择与回写另查 DetectAndAdjustIndentOptionsTask。
