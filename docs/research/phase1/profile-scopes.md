# 同一个短名怎样选实例、开关和级别

IU-263.8311.190，ToolsImpl、ScopeToolState、InspectionProfileImpl。上游由[初始化](profile-initialization.md)建立 ToolsImpl。下游的[局部检查](local-tools.md)先用文件拿候选包装器，再检查启用和适用性。需要区分以下各条路径。

## 读取一个 inspection_tool

ToolsImpl 有总开关 myEnabled、以 CustomScopesProviderEx.getAllScope() 构造的默认状态 myDefaultState 和初始为 null 的非默认作用域列表 myTools。readExternal 依次执行以下步骤。

1. level 先经 manager 的 SeverityRegistrar 按名取 severity，再用 HighlightDisplayLevel.find，取不到在 73 设 WARNING，84 覆盖默认级别。可选的 editorAttributes 直接保存外部名。128 对 enabled 做 Boolean.parseBoolean，缺失时也是 false。默认状态开关优先解析 enabled_by_default，缺失才用 enabled，160 写入。
2. 按直接 scope 子元素顺序读，缺 name 跳过。239、258 用方案 manager 的 scopesManager 查同名 NamedScope。283 对默认包装器 createCopy。**先复制作用域包装器，后读默认工具自身设置**。不能把父元素临时 XML 直接继承给每个作用域。
3. scope 属性数大于 3 或有子元素，320 克隆并剔除 name、level、enabled、editorAttributes。仍有属性或任一 content 才在 337 readSettings。scope 级别无法解析就继承第 1 步的默认级别。自身 enabled 缺失为 false。若已取得 NamedScope，在 400 用对象追加，否则在 420 按字符串追加。443 单独存 editorAttributes。
4. 首次建立子列表时若首项启用，insertTool 会设置总开关。传入 dependencies 时，按当前 scopeNames 给每个名字追加其后所有名字。初始化路径创建并填此 map，但在 InspectionProfileImpl.initialize 后续没有拿它重排。显式 setScopesOrder 才调 changeToolsOrder，双方 indexOf 为 -1 时按作用域名比较，否则整数升序，缺席的一方 -1 排在已列出的项之前。
5. 父属性数大于 4 或直接子元素多于 scope 数时，596 克隆并剔除 class、level、enabled、enabled_by_default、editorAttributes，605 再删 scope 子元素。仍有属性或内容时 621 才读入默认包装器。两处 readSettings 遇局部动态组都立即取实例，调用 ScopeToolState.tryReadSettings。其余走[包装器延迟读入](profile-supplier.md)。正常末尾 627 用第 1 步的 enabled 覆盖总开关，优先于 insertTool 中途的修改。

写出时按列表顺序写每个 scope，再写总开关、默认 level、enabled_by_default 和默认设置。getTools 和 collectTools 把默认状态放最后。状态对象已有 NamedScope 就缓存，只有缓存为空且项目非空时才 NamedScopesHolder.getScope(project, name)，查不到可重试。scopesChanged 清每个子状态和默认状态的对象缓存。getEditorAttributesKey 优先外部名，否则工具默认名，均由 TextAttributesKey.find 取得键。

## 同一组状态的读取方式

| 方法 | 选择 |
|---|---|
| getInspectionTool(element) | 无子项用默认实例。有子项、element 为空直接取第一项。否则 35 用 InjectedLanguageManager.getTopLevelFile 取最外层文件，94 取作用域，127 用 PackageSet.contains(file, DependencyValidationManager) 选第一个命中者。缺作用域、集合或文件时跳过，均不中选默认。未检查开关。 |
| getTool() | 无子列表取默认，否则取首项。InspectionProfileImpl 的 Project 重载走此路。 |
| getState(element) | 无子列表或空元素用默认。否则 32 在 ReadAction.computeBlocking 中先查 isValid，无效用默认。按顺序用集合 contains(element.getContainingFile(), manager) 选首个命中。这里没有取最外层宿主，也没有单独跳过 null 文件的条件。 |
| isEnabled(element) | 总开关关直接 false，否则取 getState 的开关。找到了禁用的作用域也不会继续找下一个。getEnabledTool 还根据 includeDoNotShow 决定是否排除 DO_NOT_SHOW 和 CONSIDERATION_ATTRIBUTES，无参布尔的重载传 true。 |
| getLevel(element)、getAttributesKey(element) | 都用 getState。无参 getLevel 固定取默认。NamedScope 重载对比作用域对象，String 级别重载要求先解析出作用域再比较 getScopeId，未找到都回默认。 |

InspectionProfileImpl.isToolEnabled 对空显示键或不存在的工具返回 false。getErrorLevel(key, element) 对不存在的工具给 WARNING，读到的严重度名无效则回退 WARNING，有工具时还会 setErrorLevel 写**默认**级别并标 POSSIBLY_CHANGED。normalizeRemovedSeverities 另行逐个处理默认项和子项，要求名字已移除且目前不再有效。按 ID 查找的 getToolById 和 findToolsById 分别取首个或全部主 ID 相等的包装器，候选用 getInspectionTool(element) 选取。

`crates/inspect/src/profile.rs` 的 Profile::read 遍历同名 XML 后代，enabled 或 enabled_by_default 有任一个是字面值 false 即将该 ID 映射到 None，未按以上顺序读取作用域。仅从代码就能区分缺 enabled、默认关闭但窄作用域打开、重叠作用域和注入两种文件身份。这里只记录分支，不推断运行命中次数。
