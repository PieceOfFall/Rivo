# 宿主与注入窗口的坐标

IU-263.8311.190。接[注入文件创建](injected-file-creation.md)和[按位置查找](injection-lookup.md)。以下偏移均为 UTF-16 单元。一个注入节点有解码后的解析范围，窗口还保存经 LeafPatcher 恢复的原文。二者长度可以不同。InjectedLanguageManagerImpl.injectedToHost 只取文件已有的缓存文档，是 DocumentWindow 才转换，否则返回原偏移或原范围。

## 段的两种范围

ShredImpl.getHostRangeMarker 默认取 SmartPsiFileRange.getRange，冻结时用 getPsiRange。getRangeInsideHost 则始终使用 PSI 范围。宿主仍在时先把 PSI 范围与宿主取交集，再减宿主起点。无范围或无交集取整个宿主。宿主缺失时有范围就原样返回，否则读元素指针的范围，再退到零长。isValid 要求宿主和标记同时存在。freezeWindow 用宿主最近提交文档和每段的 withPsiRange 重新建窗，保留前后缀、指针、解码区间和单行属性。

DocumentWindowImpl.isValid 逐一验证第 2 段到末段，第 1 段要求宿主和标记存在，且窗口对应的虚拟文件能查到缓存视图。isOneLine 要求所有段都为单行。containsRange 要求整个查询落在同一宿主段。getHostRange 查第一个起点到终点都包含的位置，返回未增长的段。

## 原文坐标的两个方向

* `hostToInjected` 在首标记缺失或偏移早于首起点时返回首前缀长度。逐段先累计前缀，存在当前标记后，若没有下一标记或位置严格早于下一起点，就在 178 将超过当前终点的位置裁到终点，返回累计量加段内距离。否则累加当前原长度和后缀，进入下一段。段间空隙映射到前段正文末，恰为下一段起点时进入下一段。未返回时用总长减末后缀。
* `injectedToHost(offset, preferLeftFragment, skipEmptyShreds)` 对首前缀内偏移给第一宿主起点，首标记缺失则 0。逐段跳过缺标记的项。仅跳空开关为真、偏右、宿主零长且无前后缀时才跳过整个空段。扣前缀后为负取左侧上一段终点或右侧当前起点减一。为零取当前起点。小于段长或等于段长且偏左时返回当前起点加剩余偏移。否则扣段长和后缀，记下本段终点继续。耗尽取末段终点或 0。
* 显式 minHostOffset 重载打开跳空开关。单偏移重载在 4 和 12 以关闭跳空分别算左、右，相等直接返回。33 从宿主文档取首个编辑器，没有时选左。EditorWindow 取委托后 61 取光标，77、84 比绝对距离，87 只有严格较近才选左，等距选右。
* 范围重载在 16 起点偏右且跳空。22 若起点不在任何段，findNearestTextRange 依次记段，已有候选后遇起点大于目标即停。目标早于选定段时取段前一格，否则取段后一格，立即返回。正常在 48 终点偏左且跳空。若小于起点则 67 改用偏右终点，70 取与起点的最大值。

## 可编辑部分和解码映射

intersectWithAllEditableFragments 逐段跳过前缀，以 getRangeInsideHost 的长度建立窗口正文范围，108 与请求取交集，再累计正文和后缀。TextRange.intersection 对首尾相接保留零长结果。单个零长候选遇下一项被替换，已有非空结果忽略后续空项，多个非空按段顺序返回。getNonEditableFragments 取相反的前后缀，仅处理有标记的段，连续相邻的非空片段合并。

mapInjectedOffsetToUnescaped 和 mapUnescapedOffsetToInjected 对负数直接返回。通过 getUnescapedLeafText 分别累加解码文本长度和叶原文长度，输入一侧累计达到目标时，从另一侧累计减掉越过的差额并停止。这一步只使用两种长度。`InjectedLanguageUtil.hostToInjectedUnescaped` 另走逐段 escaper。定位目标段的判断同 hostToInjected，整段成功解码时累计解码长度，失败用原长。目标段在 243 解码成功，263 对 0 到宿主段内位置之前的半开范围做二分。比较使用 escaper.getOffsetInHost 和宿主整个长度的范围，负结果换算插入点。失败直接取原相对距离。

## 行号

getLineCount 只计 LF 加一，getLineStartOffset 逐段扫前缀、宿主原文、后缀的 LF。末行终点为全文长度，其他取下行起点并排除紧邻的 LF。getLineNumber 分片累计 StringUtilKmp.getLineBreakCount，识别 LF、CR 和 CRLF，超出时回到最后一行。injectedToHostLine 对首前缀行直接取首宿主起点的行号，超过总行数减末后缀行数时返回窗口总行数，其余转换行起点后向宿主查行。前后缀行数分别为其 LF 数加一，至少为 1。

Rust 对照 `crates/java/src/resolve/injected.rs` 的 Offsets。add 跳过空段，original 按结束位置二分，只有单段完全包含才返回原文范围。这里是字节坐标。跨段区间、空段及端点的选择还需沿每个消费者分别核对。
