# 自动缩进检测的取样和计算

IU-263.8311.190。接[文件样式选择](file-code-style.md)，调用方为[文档签名](javadoc-signatures.md)。REA 取 DetectableIndentOptionsProvider、DetectAndAdjustIndentOptionsTask、IndentOptionsDetectorImpl、NewLineBlocksIterator、FormatterBasedLineIndentInfoBuilder、IndentUsageStatisticsImpl 和 IndentOptionsAdjusterImpl 等。没有在工程上运行检测。

## 启动及已有结果

* DetectableIndentOptionsProvider 排在 fileIndentOptionsProvider 的末尾，useOnFullReformat 为假。getIndentOptions 在 26 要求文件有效、可写、非 scratch，且开启 AUTODETECT_INDENTS。单测另由开关决定，生产要求不是 LightVirtualFile，未在按文件记录的 WeakHashMap 放弃名单里，文件类型为 LanguageFileType 且语言有格式化器。
* 45 取 Document，缺失返回 null。对该文档加锁，69 只接受仍有效的 TimeStampedIndentOptions。比较文档修改戳和当前默认值的 hashCode。未命中时 90 复制文件类型的缩进选项，99 关联文档，出锁后 123 提交检测，立即返回该对象。通用路径在进入此提供器前可能已直接使用关联选项，两处校验并不相同。
* IndentOptions.hashCode 从 INDENT_SIZE 起按 31 倍加续行、TAB_SIZE、是否用制表符、SMART_TABS、标签缩进、标签绝对缩进、相对缩进。equals 还比声明参数、泛型形参、调用参数、链式调用和数组元素的缩进字段，判等用到的字段多于哈希输入。
* 单测在 22 提交 Document 并同步算。通常以非阻塞读操作经 70 要求文档已提交，78 交顺序执行器。计算有 5000 毫秒限额，超时记日志后给空操作，61 指定最终动作在 UI 线程执行。获取文件失败、没有调整器同样不改变选项。

## 哪些行参与

`IndentOptionsDetectorImpl.calcLineIndentInfo` 在 4、14 要求至少三行且 VirtualFile.getLength 不超过 1048576。33、47 要求有 PSI、文档已提交、文件有效且 PSI 与 Document 文本长度相同。63 取样式，71 调 LanguageFormatting.forContext。无构建器则无法检测，IndexNotReadyException 在 getIndentOptionsAdjuster 捕获后给 null。

forContext 先检查 lang.formatter.restriction。InvalidPsiAutoFormatRestriction 的 isFormatterAllowed 总为真，错误元素判断在另一方法。ExcludedFileFormattingRestriction 按文件样式的排除列表，遇 PsiInvalidElementAccessException 拒绝。依次尝试已接管上下文的自定义构建器、语言默认构建器，最后检查 ExternalFormatProcessor.useExternalFormatter。本包未找到 externalFormatProcessor 注册。Java 默认由 intellij.java.frontback.impl.xml 指向 JavaFormattingModelBuilder。87、90 以整个 PSI 范围和 REFORMAT 模式建模型。它从文件树根、Java 通用与专用设置经 AbstractJavaBlock.newJavaBlock 建根，包装为 PsiBasedFormatterModelWithShiftIndentInside。99 取根，120 开始选块。

`NewLineBlocksIterator` 从根块、当前行 0、行首偏移 0 开始。每次 hasNext 或 next 先使栈顶成为行首块。若栈顶起点早于当前行首，则弹出，仅当结束偏移严格大于行首才展开。pushAll 在 12 对 AbstractBlock 打开 buildIndentsOnly，反向压入子块使首项先出。isStartingNewLine 在 53 检查**块自己所在行**的行首到起点，只允许普通空格、Tab、LF。失败逐行前进，越界清栈。查找与弹栈时调用 checkCanceled。

next 以实际起点所在行加一作为新行。若还有下一行，78 取本块结束偏移，严格小于新行首则 92 弹出，否则 101 展开。FormatterBasedLineIndentInfoBuilder.getBlocksStartingNewLine 在 63、68 跳过 ASTBlock 且节点是 PsiComment 的块，80、86 才追加和计数。上限是 500 个保留块，后面判为不可计数的块仍消耗该上限。

1. 行首到块起点查首个 Tab。CharArrayUtil.indexOf 返回绝对偏移或负一，rangeHasTabs 在 11 用 ifle 排除小于等于零。文件第一个字符就是 Tab 时有边界差别。命中则直接计制表行。
2. 否则收集缩进类型。getIndentOnStartOffset 沿首个子块向下，空 indent 记 CONTINUATION_WITHOUT_FIRST，对 AbstractBlock 同样打开 buildIndentsOnly。13 比较传入的 TextRange 起点和原始偏移，94 只换块，循环没有重新取子块的范围。不能另加“子块起点已变就停”的条件。
3. 最外层只能是 NONE 或 NORMAL，其余还允许 CONTINUATION_WITHOUT_FIRST。全链 NORMAL 数量必须小于二。通过则记块起点减行首，失败为不可计数。

## 相对宽度和阈值

IndentUsageStatisticsImpl 的父缩进栈从绝对 0、相对 0 开始。制表行只加自身计数，不可计数的行不动状态。普通行取当前绝对值减前一绝对值。负数时 13 退栈至仅余底项或顶项绝对值不大于当前，恢复该层的绝对与相对值再求差。差为零就沿用上一相对值，否则 65 压入新对。74 对该相对宽度计一次，更新前值。只有当前绝对值大于零才增加空格行数。最后按次数降序，同次数按相对宽度降序。

* 制表行多于空格行，且原来不用制表符时，先算旧续行宽除以旧普通宽的整数商，原宽为零用一。启用制表符，普通宽设为 TAB_SIZE，续行宽为 TAB_SIZE 乘旧商。
* 否则只有空格行占两者总和严格超过 0.8 才关制表符。无统计项不改宽度。取第一名，为零才取第二名。候选至多 8 且次数除以空格行数严格超过 0.8 才返回，调用方只采纳正数。字节码在 isSpacesUsed 30 和 getPositiveIndentSize 85 都用 ifle 跳过，等于阈值不成立。
* 最终 adjustOptions 重新找文件。23、32 以当时默认值覆盖先前关联的对象，40 执行调整，58、69 更新修改戳和原始默认值哈希。与默认值不同才在 88、96 标记 detected 与 overrideLanguageOptions，107 发文件设置变更事件。

Rust 对照 `crates/java/src/navigation/java_doc/indent.rs` 的 indent、normal、detect、choose。Rust 先看 EditorConfig 和文本大小，再遍历 tree-sitter 的首个行节点，按父节点种类认定普通行，Tab 用 contains，宽度数组只存 0 到 8。两个严格比例门槛有对应实现。制表占优时 choose 直接给 None 并回退 4，IDEA 还要看配置的制表宽与原始开关。格式化块分类与检测完成前后的读取都须独立核对。
