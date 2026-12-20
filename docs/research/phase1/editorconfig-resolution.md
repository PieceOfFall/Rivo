# EditorConfig 文件、匹配和覆盖

IU-263.8311.190，供[文件代码样式](file-code-style.md)使用。REA 取 editorconfig.backend.jar、intellij.libraries.ec4j.core.jar 内的 EditorConfigPropertiesService、Utils、EditorConfigParser、EditorConfigModelHandler、Section、Glob 等。Ec4j 的 Version.CURRENT 为 0.12.0-final。以下只依赖随包实现，未读取用户项目以外的配置文件。

## 从当前目录到外层

* Utils.processEditorConfig 先清除虚拟文件的 EDITOR_CONFIGS。getFilePath 对本地文件取 canonical path，非本地文件按项目基路径和默认扩展名构造。缺路径给空表和空列表。路径仅用于此处准入，随后 getPropertiesAndEditorConfigs 实际按 VirtualFile.getPath 合并。相关配置文件列表另写回用户数据。
* EditorConfigRegistry.shouldStopAtProjectRoot 读 editor.config.stop.at.project.root，插件描述符默认 false。单测且未要求跳过项目根时也为真。关闭则 getRootDirs 直接给空集合。开启时取 BaseProjectDirectories 加本地的 IDE 配置目录，以 ProjectRootModificationTracker 失效。parentDirsFrom 从目录本身或文件的父目录开始，包含遇到的首个边界目录。
* relevantEditorConfigsFor 在 64 以目录 URL 对 ConcurrentHashMap.compute。已有解析结果直接复用。新项查该目录的 .editorconfig，文件不存在给 null，compute 不存空值。按 VirtualFileUtil.readText 读取，IOException 或 ParseException 记为 InvalidEditorConfig。80 的类型跳转中 null 经 185 继续，Invalid 在 108 直接到 196 停止向上，Valid 在 117 先加入结果，再于 131 判 isRoot，真也停止。因此近处的有效配置可在更远处遇无效配置时保留。
* 插件描述符在 BulkFileListener 上绑定 EditorConfigModificationListener。创建、删除、内容更新按文件名识别，改名对旧名和新名都判，忽略大小写。非单测或测试开关开启时遍历打开的项目。66 在项目内容中或 74 未启用根限制才在 85 通知。Utils.fireEditorConfigChanged 跳过已释放项目，清空该项目的解析缓存，递增属性服务修改计数并通知代码样式设置变化。

## 每个文件如何生成段

EditorConfigPropertiesServiceKt.makeLoader 用当前版本、默认属性类型表及 EditorConfigLoadErrorHandler。EditorConfigParser.readLine 跳过普通空格和 Tab。空行单独处理，行首井号或分号进入注释，左方括号进入段，其余按属性。U+FEFF 有独立跳过分支。名字到等号、冒号或空白为止，分隔允许等号或冒号。段模式和属性值遇换行、文件末尾或紧跟空格与 Tab 之后的井号或分号停止。末个右方括号后只能有空白。名称先经 String.toLowerCase，再由 AbstractValidatingHandler 按 Locale.US 归一。值由已知类型解析或保留原始值。

EditorConfigLoadErrorHandler 只对 isSyntaxError 且不是 PROPERTY_VALUE_MISSING 的错误抛 ParseException。ErrorEvent.ErrorType 将未闭合模式、缺赋值符、意外结束等列为语法错误。INVALID_GLOB 和 INVALID_PROPERTY_VALUE 为假，不能据此将整个文件视为解析失败。PropertyValue 对 unset 有独立表示。

结束段时 `EditorConfigModelHandler.endSection` 在 4 调 Section.Builder.applyDefaults，再 closeSection。按下列顺序对**当前段**处理，值比较用 getSource。属性表同名后写覆盖。

1. 风格为 tab、缺 indent_size 且版本至少 0.10.0，补 indent_size 为 tab。
2. 有 indent_size 且源值不是 tab，又缺 tab_width，把该值交 tab_width 的类型解析器。
3. indent_size 源值是 tab 且已有 tab_width，用后者的源值重新设置 indent_size。
4. 无 glob 的前置段只用 root 属性，取其源值与 true 忽略大小写比较，不加入匹配段列表。其他按段顺序加入。

## 模式和最终表

`Glob` 移除井号与分号前的转义，检查斜杠和双星号。仅两者都没有时用文件名末段，否则匹配整个相对路径，开头斜杠去掉一项。编译 Java Pattern，编译失败保存错误，match 直接为假。普通匹配用 matches，区分大小写。

* 单星号允许任意数量非斜杠字符，双星号转点星号，问号转单点。斜杠、双星号、斜杠这一组允许中间目录为零级。字符组支持 ! 或 ^ 开头取反。遇组内斜杠或已转义的开括号时另按字面开括号处理。
* 花括号匹配先统计跳过转义后的开闭数量。逗号选择组用非捕获分支。没有逗号且有结束括号时，按两个点尝试解析整数范围，否则保留外部字面花括号并递归处理内部。范围匹配数字捕获组，逐组拒绝缺失、以 0 开头、超出闭区间的结果。捕获值用 Integer.parseInt，此处未捕获溢出异常。

`mergeEditorConfigs` 在 6 建 LinkedHashMap，32 从列表尾向前遍历，已收集的近到远顺序在此反转。每个配置用 114 的 FileUtil.getRelativePath 取相对路径，传入所属文件系统大小写标志。父目录或相对路径不存在直接返回空表。133 按文件内声明顺序迭代，169 调 Section.match。命中在 253、258、261 用 Property.getName 与 **getSourceValue** 覆写，保留第一个插入位置，并未在这一层删除 unset 或调用 getValueAs。

Rust 对照 `crates/java/src/navigation/java_doc/mod.rs` 的 editorconfig_indent、parse_editorconfig_java_indent、editorconfig_section_matches_java。当前从工程快照向上最多 32 层，找到首个可用数字即返回，只处理 1 到 16 的 indent_size，模式检查含若干固定形式，目录名与实际相对路径未参与完整匹配。将来对齐还要保留 Rivo 的项目权限边界。
