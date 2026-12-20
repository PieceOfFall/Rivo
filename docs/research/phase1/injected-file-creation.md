# 注入 PSI 的创建与复用

IU-263.8311.190。调用方见[注入查找](injection-lookup.md)。下面区分注册的宿主相对范围、拼接且解码后的范围和窗口中的原文范围。JVM 偏移按各方法内计。

## 一轮注册

* InjectionRegistrarImpl 构造时用 PsiUtilCore.getTemplateLanguageFile，TemplateLanguageUtil.getBaseFile 返回视图基础语言的 PSI。已是 InjectedFileViewProvider 时抛 IllegalArgumentException。记录项目、上下文元素、宿主虚拟文件和 DocumentEx。
* startInjecting 写扩展名并创建新 placeInfos。上一轮 addPlace 后未清理则 33 清状态并抛错。47 记当前线程，57 通过 LanguageParserDefinitions 查不到定义则抛 UnsupportedOperationException。只有 addPlace 通过检查后才将 cleared 置假。
* addPlace 在 20 检查当前线程，未开始则清理并抛错，45 要求有效宿主。宿主基础文件和本轮一致是断言。168 取宿主范围，184、187 将相对范围转绝对并检查包含，越界清理抛错。前后缀空值改空串，266 构造 PlaceInfo，同时创建每段独有的 LiteralTextEscaper 并保存宿主文本。
* doneInjecting 先检查线程，在 try 内检查语言和至少一个段。51 取复制场景强制语言。88 检查上下文为至少一个宿主的祖先，允许自身，断言失败与正式返回条件分开。93 创建，97 和 105 两出口清掉扩展名、语言、段列表、线程和临时用户数据。此前累积的 resultFiles 和 resultReferences 不清。两者皆 null 时 getInjectedResult 才为空。
* injectReference 单独要求语言没有 ParserDefinition 且 ReferenceInjector.findById 能找到注入器。只注册单段，创建 Place，保存注入器和 Place 对，不创建普通文件。addToResults 依次追加外部结果的文件和引用。

## 解码与文件

1. createShred 调 decode，先记输出起点再加前缀。38 取 escaper 的相关文本范围与注册范围的交集。无交集时取相关文本起点的零长度段，有则在 74 调 decode。返回假时保留已写部分，142、197 分别以 0 和实际写入量调用 getOffsetInHost，传**原注册范围**，264 用成功范围再取交集。追加后缀后才在 292 形成完整的解码范围。
2. 将实际宿主范围按元素起点平移到文件，创建文件范围和宿主元素的智能指针。ShredImpl 保存前后缀、解码范围、usePsiRange 为假以及 escaper.isOneLine。按段顺序构造 Place、DocumentWindowImpl 和文件名。76 的 PsiVersioningService.createVersionedPsiElements 有上下文节点时在其版本环境执行，否则直接调用。
3. parseFile 用解码字符建 VirtualFileWindowImpl，继承宿主编码并关联语言类型，委托不能再是虚拟窗口。未强制语言时 135 经 LanguageSubstitutors 替换。154 创建文件视图，先用 createFileViewProvider(file, false) 确认模板、多根、单根之一，再创建对应注入视图。按其语言集合逐项取 ParserDefinition，260 创建文件。模板有专用内容类型则 305 设置。
4. 315 在版本修改环境读根并强制读首子节点。keepTreeFromChameleoningBack 保存 TREE_HARD_REF，断言修补前树文本等于解码串。431 再进入版本修改执行 patchLeaves。529 使用最终语言为解码串获取高亮 token，编辑器颜色管理器为空时用空列表。取消直接抛出，其他运行时错误带宿主、语言和范围上下文上抛。

## 从解码树恢复宿主文本

DocumentWindowImpl.calcText 对每个有效范围拼接前缀、委托文档原片段、后缀。按窗口修改戳缓存，有效时取委托的戳，无效为 -1。这里的原文和解析输入长度可以不同。

* LeafPatcher.visitLeaf 把 ForeignLeafPsiElement 作空串，其他取叶文本。constructTextFromHostPSI 以解码后的叶起末和当前段处理跨段。前缀和后缀各取相交部分。中间区域扣除段起点与前缀，在 294、338 用 escaper 映射起末。末端先裁到后缀之前。首次进入段时还可能补写有效范围起点到首个映射字符之间的原文。末端返回 -1 会记录错误。
* 不同的叶在修改前把原有解码文本以可复制的 UNESCAPED_TEXT 保存，并将需替换的文本放表。遍历结束后才逐项 rawReplaceWithText，清树缓存。单根和多根视图用 try/finally 标记正在修补，rootChangedImpl 此时不会调用宿主 updateText。最终 FileElement.textMatches 对照完整窗口文本，失败抛 PatchException，parseFile 再带上下文抛出。
* getUnescapedLeafText 优先读该键，非严格模式对未保存文本的叶回读 getText。与按文档窗口映射位置的 API 分开。

## 注册、冲突和复用

createAndRegisterInjected 在注入 PSI 锁下分流。基础语言根在 173 合并或创建、181 加入结果，其他根在 194 仅缓存。文件用户数据随后写入并检查文档、视图及最近提交文本。

* createOrMergeInjectedFile 在 62 先 cacheEverything。注册窗口与虚拟文件、强制缓存 PSI，把第一个段的宿主指针设为 FileContextUtil.INJECTED_IN_ELEMENT，固定树并 setShreds。203 调 registerDocument 从后向前查宿主的窗口列表。旧 PSI 缺失、无效、非注入视图或已释放时删除并释放旧窗口。
* 197 的 areRangesEqual 要求段数、各段前后缀和两个有效宿主标记的端点都相同。再要求 205 至 223 文件类型和语言对象相同，否则删除并释放旧窗口。同类型时更新旧文件上下文指针，297 调 mergePsi 后立即返回旧 PSI。文本相同不动树，文本不同时在 performNonPhysically 内通过 BlockSupportImpl.mergeTrees 得 DiffLog，调用 doActualPsiChange。
* 范围不等时 336 比较所有段对，要求严格正长度重叠。仅端点相接不冲突。冲突移除旧窗口并在 360 清缓存，继续逆序查找。未命中时 372 追加新窗口。
* 若复用旧文件，238 清新窗口缓存，271 在旧视图重做 cacheEverything。setShreds 会额外要求宿主相等、解码范围相等。若旧段可沿用就返回假，290 释放新段，否则替换并释放旧段。303 将新 token 挂回最终文件。仅依宿主范围相同无法推出复用同一批段。

Rust 对照 `crates/java/src/index/update.rs` 的 with_injection、`crates/java/src/resolve/injected.rs` 的 snippet_view 及 `injected/calls.rs` 的持有者分配。此次静态核对区分文件复用与同一文件上的段复用。增量提交时的 reparse 和高亮 token 到宿主的映射另查。
