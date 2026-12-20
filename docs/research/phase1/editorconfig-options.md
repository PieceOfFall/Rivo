# 文件缩进的覆盖顺序

IU-263.8311.190。[文件代码样式](file-code-style.md)在项目设置上建立临时副本。本文从发行包的 XML 声明和修改器、文件提供器代码，跟到 [EditorConfig 配置表](editorconfig-resolution.md)如何改变 JavaDoc 签名使用的缩进。偏移均在各自方法内。声明是否装载还受产品模块和客户端角色影响。

## 谁能先改文件设置

* 三个 codeStyleSettingsModifier 中，PrettierCodeStyleSettingsModifier 标为 first 且排在 org.editorconfig.EditorConfigCodeStyleSettingsModifier 前，后者也是 first，DetectableIndentSettingsModifier 排 last。
* Prettier 的分支检查读权限、项目状态、配置模式、codeStyleSettingsModifierEnabled。PrettierFormattingScopeKt.isPrettierFormattingAllowedFor 的默认调用掩码 4 开启内容检查，要求信任、在项目内容内且命中 GlobPatternUtil。随包默认模式只列 js、ts、jsx、tsx、cjs、cts、mjs、mts、json、vue、astro。手动配置且 formatFilesOutsideDependencyScope 才可跳过依赖范围判定，否则向项目基目录查包含 prettier 依赖的 package.json 或专门配置。
* 自定义模式覆盖 Java 时仍需配置解析成功。withTimeoutOrNull 为空时不修改。applyBasicPrettierMappings 依次对所有语言及通用 mapper 尝试写入缩进、Tab 宽度、续行缩进，三者均用 tabWidth。再按 useTabs 写风格、printWidth 写 visual_guides，存在换行设置时转小写写 end_of_line。高级配置器依次为 HTML、TypeScript 和 JS，检查 isApplied 后才写。基础和高级都未改变时返回假。
* 十个 fileIndentOptionsProvider 中，EditorConfigIndentOptionsProvider 与 ThinClientFileIndentOptionsProvider 都声明 first。后者在 intellij.platform.frontend.split.xml 注册，读文件用户数据中按项目区分的 ConcurrentHashMap。DetectableIndentOptionsProvider 处于 last，详见[自动检测](indent-detection.md)。SqlIndentOptionProvider 只对 SQL 和方言生效。Angular2Html、Vue、HTML、HttpRequest 各有语言限制，Werf 要求 GoTemplate 和 YAML 视图及对应文件类型，Helm 要求 HelmFileType 和模板数据语言。这七条条件在普通 Java 文件上不成立。另一个 fileCodeStyleProvider 扩展点的 SqlCodeStyleProvider 同样按 SQL 和方言选择。

## 默认完整模式

intellij.editorconfig.backend.xml 将 editor.config.full.settings.support 默认设为真，单测还可强制完整支持。EditorConfigSettings.ENABLED 初始为真，Utils.isEnabled 读取 getCustomSettingsIfCreated，要求存在且启用。修改器还检查虚拟文件、单测开关和项目释放状态。

1. `EditorConfigCodeStyleSettingsModifier.modifySettingsInner` 在 41 先取属性和配置文件列表，70 才检查 isEnabled。配置文件列表为空返回假。列表非空时，在 140 把自己设为 modifier，155 添加 EditorConfigPropertiesService 依赖，163 才应用属性。
2. 即使没有段匹配，或者没有任何属性写入成功，设置上也可能已经有该 modifier。上游 AsyncComputation 用 modifier 判断是否采纳临时副本及停止遍历。该修改器沿用默认的 acceptsFileIndentOptionsProviders 为假。因此不能用“未读到缩进值”推出“继续自动检测”。
3. 启用分支内 TimeoutCancellationException 记警告，允许报告且有界面时可提示禁用，其他 CancellationException 重抛，其他 Exception 记错误。处理配置表的前置调用并不在这段捕获范围内。

## 先通用再语言

`EditorConfigCodeStyleSettingsModifierKt.applyCodeStyleSettings` 在 27 取 mapper，61 针对每个 mapper 清空 processed，92 和 126 对同一张表按原 entrySet 顺序各处理一次。两轮共用 processed。仅有成功写入且允许报告才记录使用。

1. getLanguageCodeStyleProviders 先按文件语言查找可用提供器。对每个键，去掉可选的 ij_ 后若是 indent_size、indent_style、tab_width 或 continuation_indent_size，加入 any。另对 ij_ 开头的键提取后续第一个下划线前的非空语言域。遇 any 清空已有提供器并改取所有语言，其他按外部 ID 追加去重。语言 ID 默认小写，非 a 到 z 转连字符。末尾加 GeneralCodeStylePropertyMapper，其域为 all，使用 OTHER_INDENT_OPTIONS。
2. processOptions 在 84 用 toIntellijName 顺次去 ij_ 与 any_，100 查访问器。第一遍直接按此名找。第二遍要求当前语言域加下划线前缀，去前缀后只允许 LANGUAGE、COMMON 或上面四个缩进键。找不到即跳过。Java 的 LanguageCodeStylePropertyMapper 由 JavaLanguageCodeStyleSettingsProvider 提供，未显式列出缩进字段时还查缩进编辑器类型。
3. 119 预处理。先 trim。仅**原键**是 indent_size 时，值 tab 优先取属性表的 tab_width，缺失才读当前文件类型 TAB_SIZE。若原表 indent_style 精确等于 tab 且有 tab_width，连数字缩进也改用该宽度。另有 max_line_length 的 off 转 1000，其他允许空列表的选项把 none 转空字符串。
4. 依赖计算从原键去 ij_ 和本轮可能存在的语言前缀，结果为 indent_size 时，顺次尝试 continuation_indent_size 及 OverrideLanguageOptions。164、176、192 分别检查是否已处理、按无前缀查找和用同一值写入。OverrideLanguageIndentOptionsAccessor.parseString 恒真。依赖写入本身不增加 processed。207 再写主键，217 将第 2 步的名字加入 processed，即使访问器返回假。第二轮语言名仍可能保留在记录中，不能把 processed 当成最终字段集合。
5. CodeStyleFieldAccessor.getPropertyName 优先采用注解中的非空 externalName，例如 CommonCodeStyleSettings.IndentOptions.TAB_SIZE 对应 tab_width。否则 PropertyNameUtil 先处理 SPACE_WITHIN 和 SPACE_AROUND 再小写。FieldAccessorFactory 为 USE_TAB_CHARACTER 选择 indent_style 访问器，忽略大小写等于 tab 才为真。IntegerAccessor 用 Integer.parseInt，格式错误返回 null。CodeStyleFieldAccessor.set 在 fromExternal 非空后反射写入，整数小于零的 isEmpty 在读取时使用。这里没有 1 到 16 的写入限制。

## 关闭完整支持

`EditorConfigIndentOptionsProvider.getIndentOptions` 在完整支持时直接返回 null。旧模式检查项目有效且设置已启用，复制文件类型选项。Utils.configValueForKey 对四个键去空白，并把 none 或 unset 作为空值处理。indent_size 为 tab 时取 tab_width 或已有 TAB_SIZE。续行缺省用计算后的缩进。tab_width 缺省用原缩进值，原值为 tab 时例外。非空整数用 toIntOrNull，风格只接受精确的 tab 或 space。无效配置走 invalidConfigMessage，其他键仍继续。任一写入成功则设 overrideLanguageOptions 并返回副本，否则返回 null。

Rust 对照 `crates/java/src/navigation/java_doc/mod.rs` 的 editorconfig_indent 及解析方法、`indent.rs` 的调用顺序。当前主要返回一个可用数字，尚未表达“存在配置列表但无匹配属性”、两轮访问器、分支选择及独立失效。上面静态顺序不证明任何工程使用了某一种模式。
