# language= 注释从文件到宿主

IU-263.8311.190。入口包括 [CommentLanguageInjector](injection-performers.md) 和 [Java 拼接的首项及变量注释](injection-java-context.md)。JavaLanguageInjectionSupport 排除原文件是 PsiCompiledFile 的情况，父类将查找交给 InjectorUtils.findCommentInjection。不能仅查字面量紧邻的上一行。

## 文件缓存

getInjectionMap 在文件上用 CachedValuesManager 保存结果，依赖文件本身。lambda 6 检查空表，空则结果对象的值为 null。calcInjections 读取 view provider 的全文，构造 StringSearcher，搜索串 `language=`，区分大小写、向前扫描、不处理转义。末字符等号不满足 Java 标识符组成条件。71 首次 scan，172 以本次匹配起点加一继续。

每处 89 通过 PsiTreeUtil.findElementOfClassAtOffset(file,idx,PsiComment.class,false) 找注释。取得 ElementManipulators.getValueText 后在 107 用 String.trim，117 确认**去外壳且修剪后的整段**以精确前缀开头。普通文字中间的 language= 不能单独触发。158 用注释的完整 TextRange 写 TreeMap。RANGE_COMPARATOR 对 intersects 的两个范围返回 0，其他按起点差排序。[边界相接也算相交](injection-lookup.md)。

## 内容和选择

decodeMap 在 46 反复 Matcher.find。键为一个或多个非空白且不含等号的字符，接等号。值优先双引号包围、允许转义引号的片段，否则取零个或多个非空白字符。58 对键解转义，66 先去掉值的引号，69 再解转义。72 写 LinkedHashMap，同名键后值覆盖前值。CommentInjectionData 保留只读表和修剪后的全文作为显示名。language、prefix、suffix 分别取同名键，缺失给空字符串。

findCommentInjectionData 先取 CompletionUtil.getOriginalOrSelf。findClosestCommentInjectionData 要求存在文件和非空注入表，40 用目标范围取 **lowerEntry**，因此和目标接触或重叠而比较为相等的范围不成为此前项。67 按所选注释范围的起点重新找 PsiComment。此后某项条件失败不回退到更早的注释。

## 判断距离

59 取注释与目标共同父级。不存在时失败。默认重载传 treeElementsIncludeComment=true，从目标沿父链上行，保留共同父级之下的最外一项。传 false 的重载以 parent.getParent() 来判断是否停止。计算该项**起点减注释终点**，单位为文档偏移。

* 143–145 大于 120 直接失败。156 不超过 2 跳过中间节点检查。
* 其余 163 创建 prevWalker。在当前节点有前兄弟时走到该兄弟最深的末节点，否则向父级走，到共同父级或文件停止。遇到目标注释也停止。中间节点需要同时实现 PsiLanguageInjectionHost、204 isValidHost 为真、219 文本非空白才阻断。遍历到 null 也会走到成功分支，没有要求最后一步一定看见原注释。
* 成功后有 causeRef 则写入该 PsiComment，按传入支持 ID 新建 BaseInjection，写前缀、后缀、语言 ID 和显示名。是否能由该语言 ID 注册文件或引用仍需走[下游判断](concatenation-registration.md)。

Rust 对照 `76d1a4b` 的 `crates/java/src/resolve/injected.rs` 只在片段解析路径处理范围。没有在此看到按文件建立 language= 注释表及以上共同父级筛选。
