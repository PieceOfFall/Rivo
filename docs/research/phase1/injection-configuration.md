# IntelliLang 配置来源和合并

IU-263.8311.190。Configuration.App 和 Prj 都声明 LanguageInjectionConfiguration，存储名 IntelliLang.xml，开启 defaultStateAsResource。不同层的先后由读取方法决定。下文定位的是读取和组装流程，资源表另见[发行配置](injection-config-resources.md)。

## 哪个集合进入注入检查

* getInstance 取应用服务，getProjectInstance 取工程服务。Prj.getInjections(id) 在 5 先读父配置，10 读工程自己的条目，13 concat。这条路径进入[方法名筛选和 XML 规则](injection-java-context.md)，没有按后者覆盖前者。Prj.getAllInjections 则先取本层全部再追加父层，供按目标语言 ID 的 CachedValue 分组。两条顺序不同。
* 工程的 getDefaultInjections 和 getAdvancedConfiguration 委托给父层。Prj.getModificationCount 在 11 相加两层计数。App.loadState 在 13 读高级选项，18 才读规则。AdvancedConfiguration.loadState 依次处理检测设置、Language、Pattern、Subst 名称，再按 RESOLVE_REFERENCES（缺省 true）、LOOK_FOR_VAR_ASSIGNMENTS、USE_DFA_IF_AVAILABLE（后两者缺省 false）依次在值为真时设 RESOLVE、ASSIGNMENTS、DFA。后三项可由后者覆盖前者。第一项为 false 本身不会写 OFF。是否保留无法求值项、允许源码修改均默认 false。

## 发行资源

Configuration.loadDefaultInjections 遍历 org.intellij.intelliLang.injectionConfig，使用声明插件的类加载器。LanguageInjectionConfigBean 原样返回 config 路径。lambda$loadDefaultInjections$0 的 14 调 getResources，可能枚举多个 URL，86 按 URL.getFile 去重，102、110 打开并 load。缺失或读取异常记警告，ProcessCanceledException 重抛。按活动支持 ID 作外层循环，加载到的配置作内层，依次追加对应支持下的规则，结果只读。

load 接受根节点 LanguageInjectionConfiguration，或者根及其直接 component 子节点中首个 name 为 LanguageInjectionConfiguration 的 component。无匹配返回 null。该调用方使用 cfgList.add(load(stream))，没有过滤 null。不能假设不合法根总是被平滑跳过。匹配时使用普通 Configuration，基类 getDefaultInjections 为空。

## 单个状态

1. 基类 loadState 先清当前规则。按 ID 建活动支持表，每个 injection 子节点取 injector-id，153 无支持则构造 BaseInjection，163 有支持则调用其 createInjection。JavaLanguageInjectionSupport 直接建立支持 ID 为 java 的 BaseInjection。172 读状态。
2. BaseInjection 取第一个 display-name 的修剪文本、language 属性。prefix、suffix、value-pattern、ignore-pattern 优先同名子节点的 value 属性，否则用节点内容。缺少 single-file 或缺其 value 时默认 true。这条缺省只适用于 loadState，新构造但未加载配置的 BaseInjection.mySingleFile 是布尔初值 false。
3. 运行 readExternalImpl，按 XML 顺序取 place，disabled 解析为 true 才禁用。用对应支持的 patternClasses、原始文本和显示名生成[匹配模式](injection-patterns.md)。位置列表为空才调 generatePlaces。180 的 dropKnownInvalidPlaces 移除包含 `matches("[^${}/\\]+")` 的旧模式文本。若原位置非空且过滤后变空则丢弃整个规则。原本为空的规则不受此条件影响。
4. 最后安排 importPlaces(getDefaultInjections())。项目的 invokeAfterReload 委托应用层，应用在卸载中暂存其余时立即执行。默认项按支持 ID 分组，遍历活动支持调用 importInjections。

## 重叠与相等

importInjections 先用**当前已有**的规则建位置到规则的多值表。对每条待导入项，无位置时只在已有集合不包含它时添加。有位置但没有交集直接添加。存在交集则逐个检查匹配集合，232 发现完全相等就跳过整条待导入项。250 仅记第一个 sameLanguageParameters 为真的已有对象。没有这样的对象就不添加。273 复制该对象，283 mergeOriginalPlacesFrom(other,true)，按原顺序只追加原先不存在的位置，保留被追加位置的开关。290 与旧值不等才排入替换。匹配表在本批没有随待添加列表增长而更新。

* InjectionPlace.equals 和 hashCode 只看元素模式，禁用开关不参与位置交集。
* BaseInjection.sameLanguageParameters 看语言 ID、前缀、后缀、值模式原串、singleFile。equals 另比显示名、位置数量、各位置开关和有序位置数组。这里未直接比支持 ID 或忽略模式。
* importPlaces 有待加规则时在 113 增加修改计数，121 调 replaceInjections(...,true)。强制本层时按支持 ID 移除旧项、在尾部追加新项，有改动再增计数。非强制时 Prj 若能在父层移除指定旧项，就在父层加入新项并返回，否则改本层。

## 重载和失效

getState 按支持 ID 的排序键遍历，将本层每个列表转集合，移除默认规则。剩余按显示名、再按位置列表字典序排序。启用在前，再比较位置模式字符串。Configuration 同时监听配置和语言支持扩展变动。reloadInjections 在 1 先序列化，9 清列表，17 清模式编译器缓存，22 重新 loadState 并通知修改。App 重写先调父类，再重新读取默认资源。

App 的 DynamicPluginListener 在卸载前保留默认表，卸载完成先执行 reloadInjections，清卸载标记，再从队尾 removeLast 逐一执行延后的任务，最后增加修改计数。默认表和当前生效表须分别考虑插件是否已经卸载。

Rust 对照 `76d1a4b` 的 `crates/java/src/index/mod.rs` 中项目快照与 `crates/java/src/resolve/injected.rs` 中片段缓存。未看到此处双层 IntelliLang 配置、模式和插件重载的处理。实际启用项还取决于同版模块装载、用户及工程状态。
