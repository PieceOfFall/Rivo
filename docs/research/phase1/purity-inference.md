# 源码副作用推断的两次判断

IU-263.8311.190。[推断索引](source-inference-index.md)的 `PurityInferenceVisitor` 先产生轻树范围。`JavaSourceInference.findMutationSignature` 需要时才在 PSI 中解析这些范围，生成[变更签名](mutation-signatures.md)。

## 轻树访问器

* `visitNode` 在 32 处理赋值的第一个子节点，69 处理前后缀 ++、-- 的表达式。`addMutation` 对无限定或最外表达式为 this 且其下无表达式的引用，用名字访问本类字段修饰表。找到非 static 修饰列表时，构造器直接忽略，其他在 99 设置 mutatesThis 后返回。此处没有先按方法局部声明消歧。其他非空左值在 108 加入待恢复列表。
* 78 检查调用。普通方法调用，以及含直接表达式列表或匿名类的新建表达式各记一次。只有数组维度的 new 不计入。调用数超过一立即无法给出纯度。
* 处理有效无限定的引用时，先查字段表里有无 volatile，再在 184 用 `FileLocalResolver.resolveLocally` 重查，只有目标是真正 FIELD 且 219 确认显式 volatile 才记 volatile 读取。非构造器有该读取时纯度未知。`visitNode` 返回是否还可继续。未知时 `getResult` 给 null，否则记录 mutatesThis、相对块起点的所有待查范围、可缺的唯一调用范围。

### 轻树文件内查名

`resolveLocally` 缺直接标识符给 UNKNOWN。没有父节点、直接父节点是方法调用或引用自身有表达式限定时给 NON_LOCAL。所以即使 this 形式通过访问器的初筛，仍可能无法从这里取得 FIELD。62 每层检查取消，98 取声明，140 按名核对。找到前若已跨过 CLASS 或 ANONYMOUS_CLASS，字段及 record 分量给 NON_LOCAL，其他给 UNKNOWN。否则 196 返回目标。走完没找到给 NON_LOCAL。两种无目标结果的 `getTarget` 都为空。

* 代码块查位于当前子节点之前的声明语句，再展开局部变量。声明语句和资源列表按严格小于子节点起始偏移过滤。for 展开先前各语句，try 展开先前资源列表。递入这些子作用域时不再传原位置。
* 增强 for 和 catch 取直接参数，方法和 lambda 取参数列表中的形参。CLASS 先列字段，再列 record 头中的分量。其余节点没有声明。这条查找有独立的轻树规则。

## PSI 中恢复写入和调用

`PurityInferenceResult.getMutationSignature` 在 16 先判是否写到非局部对象。对每个范围恢复 PsiExpression，恢复失败抛 CannotRestoreExpressionException。引用解析为局部变量或形参时可继续。数组元素写要求数组表达式直接是引用，且解析为局部变量，另过 `isLocallyCreatedArray`。其他写入直接给 UNKNOWN。

`isLocallyCreatedArray` 允许无初始值或初始值为 PsiNewExpression。38、41 用方法范围内的 `ReferencesSearch.search(...).findAll()` 检查该局部量所有写引用。`PsiUtil.isAccessedForWriting` 越过括号，看赋值左侧或 ++、--。每个写引用都要找到赋值父节点且右侧为 PsiNewExpression，否则拒绝。对数组元素的写与对数组变量本身重新赋值分别判定。

`fromCalls` 没有调用在 7 给 TRANSPARENT。否则恢复唯一的 PsiCallExpression，112 解析。以下顺序由跳转目标核对。

1. 若目标为当前方法或已在源码推断递归栈中，且当前未标记 mutatesThis，185 给 PURE。已标记时还要求调用为有效无限定的方法调用，失败在 195 给 UNKNOWN。
2. 其余情况包括没有解析到目标，209 调 `MutationSignature.fromCall`。222 接受纯或透明调用。236 也接受恰等于仅修改接收者、且调用为有效无限定的方法调用。接受后若当前是构造器，273 返回 PURE，其他保留调用签名。拒绝在 288 给 UNKNOWN。
3. 上面两处有效无限定由 `ExpressionUtil.isEffectivelyUnqualified` 判。去掉限定表达式括号后，无限定直接通过。属于 PsiQualifiedExpression 时若没有限定类引用也通过，否则要求该引用解析结果与最近包含类为同一对象。其他拒绝。
4. 外层已标记 mutatesThis 时 47 再调用 `alsoMutatesThis`。UNKNOWN 保持未知，纯或透明转为仅修改接收者，已有该位保留，否则还保留 IO 和参数位。

Rivo 对照 `crates/java/src/navigation/java_doc/expressions/mutation.rs` 的 `mutation`、`unqualified_read`。该实现遍历语法树，通过字段和局部定义过滤写入，用数组与别名的定义偏移集合判断重叠，跟踪单次调用及递归。重点核对 volatile 的两级限定判断、全方法引用搜索、递归接收者和透明签名的消费者。此处只记录静态分支，引用搜索执行器及调用目标判定仍须从各自入口继续追查。
