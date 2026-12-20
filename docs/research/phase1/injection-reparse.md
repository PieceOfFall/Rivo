# 宿主提交与注入 PSI 重解析

IU-263.8311.190。关联[初次创建](injected-file-creation.md)、[窗口位置](injection-offsets.md)和[注入高亮](injected-highlighting.md)。同一注入视图可在后续查找中被使用，因而需要核对文档版本变动时的替换过程。

## 先准备，后应用

DocumentCommitThread.doCommit 在 629 调 BlockSupportImpl.reparse 生成宿主结果，635 把文档、PSI 文件、改变的 PSI 范围、进度指示、旧根和新根传给 reparseChangedInjectedFragments。PsiDocumentManagerImpl 取与改变区域相关的缓存窗口，无则空列表。复制后按最后一段宿主终点降序，排序的键提取发生在循环内的非空判断之前。循环只处理有宿主范围、存在且有效的缓存注入文件。

InjectedLanguageUtil.reparse 保留原注入语言和虚拟文件，取宿主视图的虚拟文件，调用 InjectionRegistrarImpl.reparse。返回 null 时调用 InjectedEditorWindowTracker.disposeEditorFor。调用方只收集非空 BooleanRunnable。返回空、返回恒真的任务、任务执行失败三者有不同后果。

## 准备每段

1. 在 InjectionRegistrarImpl.reparse 的 116 读取旧窗口**当前**文本，142 读取旧注入 PSI 节点的文本。两者相等就返回执行时恒真的任务。其他情况下，若窗口为单行且新旧文本中 LF 的存在性改变，直接返回 null。
2. 逐段取旧宿主，缺失失败。288 取宿主指针的 PSI 范围，调用 SelfElementInfo.calcActualRangeAfterDocumentEvents，贪心参数为 true。自上次提交以来没有事件、该虚拟文件无 SmartPointerTracker、[重放事件](marker-updates.md)后标记丢失都会中止。
3. 324 第一次 findNewInjectionHost。按下节规则在旧宿主文件或新子树找相同类型的宿主。找不到失败。取找到的节点范围，353 右移旧根的起点，记为 I。360 获取原段范围标记，丢失或其起点早于 I 的起点时失败。395–405 将标记左移 I 的起点，作为新宿主内的相对范围。
4. 建 PlaceInfo，保留段前后缀及 I。458 decode 追加解码字符。另用前缀、**新宿主原文按 decode 后的 rangeInHostElement 截取**、后缀拼窗口文本。解析用字符流和窗口显示文本必须分开。此路径没有再次查询注入规则来决定语言。
5. 530 断言宿主文档仍未提交。580 用 PsiVersioningService.createVersionedPsiElements 对旧节点建立版本，parseFile 的两个语言参数均为原注入语言，使用原虚拟文件名。593 取旧视图缓存的 PSI 文件。在 ourInjectionPsiLock 下按新节点数组的索引取旧文件，667 调 mergeTrees 生成等长 DiffLog 数组。没有按语言名重新排序的步骤。

## 两次定位的规则

findNewInjectionHost 取旧根起点 S、新旧根长度 N、O，传入范围 [a,b]。比较使用新长度 N。

| JVM 分支 | 条件 | 查找树及查找坐标 |
|---|---|---|
| 74 | b ≤ S | hostPsiFile，保持 [a,b] |
| 119 | 前支不成立且 a ≥ S + N | hostPsiFile，两端都加 N − O。134–161 的长度顺序决定符号 |
| 171 | 其余 | newRoot.getPsi，若是文件则优先宿主语言 PSI，缺失取 base language，两端都减 S |

274 通过 Identikit.fromPsi 保存旧宿主实现类名、元素类型编号和宿主文件语言 ID，287 在选定节点 findInside。此处捕获 IllegalArgumentException 返回 null。

Identikit.ByType.findInside 在 10 按起点取元素。若空且正好是长度终点，31 取最深末节点。仍空则失败。findParent 首先检查锚点起点等于所求起点。只要终点不足便向父级走，遇 null 或目录停止。终点相等期间逐级检查实现类名**相等**、元素类型存在且编号相同，首个成功即返回。父级循环没有每次再比较起点。零长查询若缺结果或结果起点不符，并且锚点起点仍等于查询终点，则在 94 向前取叶子，112 重试。

## 提交与重新缓存

PsiDocumentManagerBase.commitToExistingPsi 先逐个执行 finishProcessors。同步提交断言成功，返回 false 就停止。轻量提交记 fork、冻结文档和事件水位，普通提交 publishCommit 后按虚拟文件更新指针。对已缓存的各视图调用 contentsSynchronized，再按顺序执行准备好的 reparseInjectedProcessors，任一 false 就返回 false。

注入任务包在旧视图 performNonPhysically 和 DebugUtil.performPsiModification 内。lambda$reparse$4 每个 DiffLog 在 29 调 doActualPsiChange，然后对旧段和对应 PlaceInfo 做 zip。lambda$reparse$5 的 49 再次定位，此时新旧根**均取提交后的宿主文件根**，类型模板是准备阶段找到的节点，目标是当时的 I。64 调 ShredImpl.withRange，要求非空新宿主。这里没有首轮的 null 退出分支。

withRange 每次重建宿主智能指针。先按 calcRangeInsideHostElement(false) 取当前范围，宿主存在时与宿主范围求交，交集转相对坐标，交集缺失取整个宿主。宿主丢失则依次取现有标记、宿主指针范围、零点。只有新的宿主内范围不同才重建文件范围指针，平移量用新宿主指针的当前起点。新段继承原前后缀、usePsiRange 和单行标志，更新解码范围。lambda$reparse$4 在 77 调 cacheEverything，并断言旧窗口现读文本等于准备阶段读取的 newText。PsiDocumentManagerImpl.finishCommitWithPublishing 调父类后对有关文件清理无效窗口，允许写时再销毁失效编辑器。

## Rust 对照

`76d1a4b` 的 `crates/java/src/index/mod.rs` 中 invalidate 将相对路径标为变化，无法取相对路径时要求扫描。snapshot_for 还检查请求指向的文件版本。`crates/java/src/resolve/injected.rs` 中的 Offsets 保存范围映射。当前两处未见按提交前后两个根重定位同一组注入 PSI 的过程。后续要把文档提交、窗口失效和整份索引快照变化分别核对，不能将旧窗口存在推成其 PSI 仍可复用。
