# 文档事件怎样改变宿主的 PSI 范围

IU-263.8311.190。[注入重解析](injection-reparse.md)走 SelfElementInfo.Companion.calcActualRangeAfterDocumentEvents → MarkerCache.Companion.getUpdatedRange。调用者传入左右都贪心的 PSI 范围，此处不借用运行中编辑器高亮器的坐标。

## 快照与事件

1. 以最后提交的 FrozenDocument 为起点。每个事件都与**该初始快照**比较，initialStartOffset 为零且 initialOldLength 等于快照长度，则在 115 构造标有全文替换的新事件。只要原事件列表有一个满足条件，297 创建 ManualRangeMarker 时就允许跨外部修改保留位置。此开关和事件本身的 wholeTextReplaced 分开。DocumentEventImpl 构造时还要求传入文档长度非零才保留全文替换标志。
2. 按原顺序重放。348 调 FrozenDocument.applyEvent，按当前偏移删除原片段、同处插入新片段、设修改戳 0，产生新快照。370 将事件的文档换成新快照。378 更新标记，另传修改前快照。标记一旦变成 null，余下事件仍更新快照，不再重建标记。
3. ManualRangeMarker.getUpdatedRange 在 20、28 先看跨外部修改开关和 PersistentRangeMarkerUtil.shouldTranslateViaDiff。全文替换直接满足后者，否则要求事件起点小于标记终点、旧片段终点大于标记起点，且 `5 × max(新长度,旧长度) ≥ 4 × 事件文档长度`。长度取事件所绑定的**新快照**。

## 尝试严格行映射

已有 LinesCols 则复用，否则在旧快照把两端分成行号和距行首的列。超出文档或列为负数时失败。70 调 PersistentRangeMarker.translateViaDiff，两行都用 DocumentEventImpl.translateLineViaDiffStrict。行必须在新文档内。保留原列相加后，起点必须严格小于文件长度，终点可以等于文件长度，且终点不早于起点，行序和同一行内的列序也不得逆转。没有按新行长度截列的步骤。成功则保存翻译后的行列并直接返回，失败或 FilesTooBigForDiffException 转到普通更新。

* DocumentLineDiff 区分两位边界上下文。变化前一字符为 CR 时旧片段开头拼 CR，行集起点减一。新片段后一字符为 LF 时旧片段末拼 LF。按上下文缓存 OldFragmentData，旧行去分隔符并仅保留两端落在原片段内的行，空结果用单个空字符串。initializeChanges 的 23、30、33 分别取旧行、Diff.splitLines 新行、Diff.buildChanges。缓存可用结果或过大标记，后者再查会重新抛异常。
* 比较先裁掉相同前缀和不重叠的相同后缀。剩下一侧为空时直接返回单个变化，两侧都空则无变化。否则用同一个 Enumerator 编号。Diff.doBuildChanges 的 13 通过 Reindexer.discardUnique 依次保留也出现在另一序列的编号，并记原索引。两侧均空直接记整段变化。其余在 87 运行 MyersLCS.executeWithThreshold。阈值取 `max(20000 + 10 × floor(sqrt(n+m)), 20000)`，内层不超过 n+m。超出后 122 改用 PatienceIntLCS.execute(true)，140 将变化位图恢复到原索引。
* Patience 回退从计数 2 起步，每层裁相同首尾，计数到 0 时检查缩减比例，下一层计数最低 -1。用 UniqueLCS 的配对分割子问题，无配对且减后的计数仍非负时再检查缩减，随后用 MyersLCS.executeLinear。checkReduction 的 4、15 读**对象字段**，两侧的剩余长度分别乘二均不小于各自原长度才抛 FilesTooBigForDiffException。不能把同名参数和字段混在一起。
* 无变化或目标行早于变化起点则保持原行。其他行先减去变化起始行。DocumentLineDiff.translateLineStrict 的 35 传默认掩码 4，Diff.translateLine$default 的 6 把 approximate 设为 false。用原行逐个比较变化起点，落在已删除区间立即返回 -1，完整经过一项才把新增行数减删除行数累计到结果。成功后再加回起始行。

## 普通更新

ManualRangeMarker 在 141 调 RangeMarkerImpl.applyChange，左右贪心均 true，stickyRight 为 false。记标记两端为 a,b，事件起点 p、旧终点 q、新终点 r、长度差 d = r − q。对于 a < b，下表从上到下第一次满足即返回。74 和 158 的非贪心特例不进入。

| applyChange 偏移 | 条件 | 更新 |
|---|---|---|
| 61 | p > b | 原范围 |
| 134 | a > q | 两端加 d |
| 238–264 | a ≤ p 且 q ≤ b | [a,b+d]，在左右任一端纯插入都包含新文本 |
| 269–308 | p ≤ a ≤ q 且 q < b | [r,b+d] |
| 313–333 | a < p 且 q ≥ b | [a,p] |
| 334–337 | 其余 | -1，标记消失 |

对于 a = b，35 交 processIfOnePoint。若 p < a < q 则消失。在该点纯插入且向右贪心时扩展到 r。其余若 a > q，或 a = q 且旧长度为正，则点加 d，否则原地保留。不能将空范围当作普通两端区间。

普通更新有效后，159 再查移动插入，即旧长度零且 moveOffset 与事件起点不同。若**更新后**范围完整在 [moveOffset, moveOffset + 新长度] 内，两端再加 p − moveOffset。234 构造新标记，不再保留旧行列。严格行映射成功的提前返回路径不做这次移动。

Rust 对照 `76d1a4b` 的 `crates/java/src/index/mod.rs` 中 snapshot_for 和 `crates/java/src/resolve/injected.rs` 中 Offsets。按文件版本重取快照和按段反查位置均不能单独说明上述事件重放。这里确定了进入严格行映射的门槛和回退分支，序列比较中多条同长公共子序列的内部取舍尚需核对。
