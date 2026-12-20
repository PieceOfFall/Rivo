# 应用级检查器从注册到实例

IU-263.8311.190，沿 InspectionToolRegistrar、InspectionToolRegistrarKt、InspectionEP、LocalInspectionEP、HighlightDisplayKey、InspectionToolWrapper 和 InspectionToolsSupplier 查同版 XML、反编译和方法字节偏移。这里的工厂决定[当前检查方案](profile-selection.md)可用的包装器集合。项目级供应者还会追加动态检查。

## 工厂列表

* 应用 InspectionToolRegistrar 构造时在 15、25 分别创建工厂和短名表。39 注册 inspectionToolProvider，61 注册 localInspection，79 注册 globalInspection，84 保存工厂表的 values 视图。表按 provider 或 EP 对象关联工厂列表。不能用这三次注册的顺序推出所有检查器最终执行的全序。
* 早期 provider 遍历 getInspectionClasses。每个类的 supplier 取无参构造，setAccessible(true) 后创建，再由 InspectionWrapperUtil.wrapTool 按 LocalInspectionTool 或 GlobalInspectionTool 包装，缺 name provider 时尝试设置包装器的扩展。其他类型抛 RuntimeException。supplier 重抛 ProcessCanceledException，其他 Exception 以 plugin ID 报错后可返回 null。这里未在同版静态 XML 中找到该旧 provider EP 的实现。
* `registerInspection` 在 2 先 checkForDuplicateShortName。共享短名表用 put 得到旧声明，若重复则在 50、62 实例化新旧工具以取类名，96 报插件错误。该表的写入早于 isInternal 筛选。非内部应用遇内部项才返回 null。其余按 LocalInspectionEP 类型创建本地或全局包装器工厂。运行前仍须考虑实际加载的扩展。
* `createTools` 在 77 先检查取消，82 逐个调用 supplier，非 null 再于 99 checkTool，通过才在 108 加入。全局包装器跳过本地 ID 校验。局部 16 取 ID、27 调 LocalInspectionTool.isValidID，要求非空且整串匹配 `[a-zA-Z_0-9.-]+`。此检查内取得非法 ID 或捕获 Throwable 均会构造禁用消息，105 记录错误，返回非空消息让上层跳过工具。

## 短名、抑制名和显示键

InspectionEP.getShortName 在 implementationClass 为 null 时先抛 IllegalArgumentException，即使有显式短名也先做这一检查。否则有 shortName 就使用，缺省以实现类简单名先去 Inspection 再去 InspectionBase 的尾缀。enabledByDefault 默认 false，applyToDialects 默认 true。级别缺失用 WARNING，指定名通过 [HighlightDisplayLevel](severity-registry.md) 查不到时报告插件错误再回退 WARNING。

`LocalInspectionEP.id` 的 XML 注解是 **suppressId**。普通扩展自己的 id 属性不填这个字段。local wrapper 有 EP 时按该字段或短名取 ID，以 alternativeId 取备用 ID。无 EP 则委托工具，LocalInspectionTool.getID 默认先问 LocalDefaultNameProvider，未给时用短名。Global 的基类包装器以短名为 ID。getDefaultLevel、isEnabledByDefault、语言、editorAttributes、runForWholeFile 等在有 EP 时各自以 EP 字段为准。

1. `InspectionProfileImpl.getHighlightDisplayKey` 在 19 按短名 find，缺失时在全局锁下 34 再查。76 对 local 注册工具 ID、备用 ID 和惰性 displayName，89 其余工具注册短名及 null 备用项。注册未成功在 110 再 find。
2. HighlightDisplayKey 持有四张并发表。构造即写 shortName 表，ID 与短名不同才写 ID 表。注册后存可计算的显示名与非 null 的备用 ID。重复短名走错误记录并返回 null。findById 优先 ID 表，再以输入作短名查键且要求键里的实际 ID 相同。备用 ID 单独取，不经 findById。
3. `InspectionToolWrapper.getDisplayKey` 缓存非空键，查不到时下次继续 find。unregister 先移除短名对应的键，存在才按原 ID 从 ID 表移除，同时移除备用 ID 和显示名。这里不逐个清理已有 wrapper 的缓存。

## 实例与设置

* LocalInspectionToolWrapper 直接收到实例时，先 `InspectionToolRegistrar.findInspectionEP`，29 按 shortName 取 EP，缺失才查类缓存。81 按实现全类名 findFirstSafe，102 用 NULL_EP 表示缓存未命中，105 cacheOrGet。GlobalInspectionToolWrapper 构造只按全局短名索引查 EP。
* EP 包装器首次 getTool 在 12 进入监视器并二次检查，26 经 EP.instantiateTool 用 application 创建实例并设置 name provider。存在暂存设置则 41 调 ScopeToolState.tryReadSettings，成功或 InvalidDataException 后都清暂存，后者在 73 记错。77、84 校验实例与 EP 的短名是否一致，138 不一致记插件错误。正常返回前发布 volatile myTool。isInitialized 只检查该字段。
* readSettings 在锁内判断实例存在性，未实例化时只保存 XML 元素，已经实例化才直接反序列化。writeSettings 有实例则交工具写入，无实例却有暂存元素则克隆属性和全部内容。tryReadSettings 重抛取消与 InvalidDataException，其余 Exception 转带短名的 InvalidDataException。tryWriteSettings 重抛取消与 WriteExternalException，其余 Exception 转运行时错误。
* 普通 local 和 global 的 createCopy 都走基类复制构造，复用 EP，锁住来源，39 克隆未消费 XML。若来源实例为空则保持空。若已经初始化，有 EP 在 88 重新实例化，无 EP 在 75 走 InspectionToolsRegistrarCore.instantiateTool，以 ReflectionUtil.newInstance 构造，RuntimeException 记 cause 后可返回 null。此处不会自动把原实例当前字段写回副本。`InspectionProfileImpl.copyToolSettings` 会额外对已初始化来源做写出和读回。

## 注册变化

InspectionToolsSupplier.addListener 有 parentDisposable 时绑定其生命周期，dispose 清监听器。应用工厂监听各 EP，新增时先注册，再通过 factory 得到包装器向监听器发 toolAdded，清类名缓存。移除时从表删掉该项的 factory 列表，按工厂第一次取得的包装器短名 unregister，fireToolRemoved 内会**再调用工厂**，以其结果通知移除。已初始化时按实例类清缓存，未初始化走 Integer.TYPE，移除检查声明还会删短名表。监听新增路径没有照搬 createTools 里的 checkTool 循环。

`crates/inspect/src/lib.rs` 和 `crates/inspect/src/profile.rs` 主要按硬编码检查与配置名分派。核对时要区分声明、工厂、实例、按作用域复制的包装器和最终局部工具，不能按一个字符串把这些对象视作同一生命周期。
