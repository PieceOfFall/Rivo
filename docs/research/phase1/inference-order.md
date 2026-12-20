# 附加约束和变量按什么顺序求解

IU-263.8311.190。承接[收集附加约束](inference-inputs.md)及[会话入口](inference-container.md)。这里的指令位置分别属于 `graphInference` 下同名方法。

## 输入、输出如何形成

`InputOutputConstraintFormula.getInputVariables` 对函数式表达式先检查目标类型本身是否推断变量，是则只返回这一个变量。目标可作函数式类型时，lambda 在 69 先求 ground target，87 取接口方法。在 126、145 判断隐式形参的 lambda 或非精确方法引用，只有这两类在 206 收集已替换的接口形参类型的依赖。返回类型存在时 244 交给子类。

* `ExpressionCompatibilityConstraint` 对非 void 的 lambda，逐个取返回表达式，以返回类型为目标递归取输入。
* `CheckedExceptionCompatibilityConstraint` 直接收集已替换返回类型的依赖。
* 找到接口方法即返回集合，即使为空。未在上述分支返回时，括号转入内部，条件表达式合并两臂且保留非 null 一侧，switch 在 402 按结果表达式收集后将空集转为 null，其他返回 null。
* `getOutputVariables` 从目标 T 的全部依赖中减去输入集合，空时返回 null。会话对各约束的输出取并集。输入的 null 和空集在调度中都可以优先处理。

## 每次选择一批

`InferenceSession.buildSubset` 在 2、8 分别对待处理集合和忽略集合取输出快照。按插入顺序遍历待处理约束。

1. 非输入输出约束直接入普通候选。其余对每个输入 V 取 `V.getDependencies` 再加 V 本身。没有 capture 时先在 159 检查忽略输出中是否有某项的依赖与此集合相交。相交则 171 把整条约束加入忽略集并停止检查此条。否则在 184 对普通输出做同样的依赖相交判断。
2. 192 另用 `retainAll` 检查输入依赖与普通输出本身的交集，此项包含有 capture 的路径。任何一项阻塞就不选。通过者加入普通候选，输入为空或 null 的同时加入优先集合。
3. 普通候选全空时，303 从待处理集合移除忽略集，仍有内容就在 326、334 仅取首项。若存在无输入的优先集合，则仅采用它。357 从待处理集合移走选中的约束，然后才开始求解。
4. `proceedWithAdditionalConstraints` 对本批所有输入输出约束收集待解变量。`collectVarsToResolve` 在 47 先按各输入收其依赖，58 再加入输入自己，使用 LinkedHashSet。87 调用 `resolveSubsetOrdered`，每批从 EMPTY 开始，批内按依赖分组求解，每次把求出的替换合并进本批替换器。非输入输出约束不增加待解变量。

`processOneConstraint` 在 3 就地应用本批替换，33 给输入输出表达式 `forceType`，38 加入会话，42 重跑[化简](inference-reduction.md)和[并入](inference-incorporation.md)。失败则 49 返回 false，中断附加约束循环。成功且是 lambda 的表达式兼容约束时，119 以当前类型求得的 ground target 和是否为非 proper 类型继续收集返回表达式。`doInfer` 在 264 调完附加约束后 267 直接 pop，275 仍求界。此处丢弃的是布尔值，先前登记的错误和变量变化仍在会话上。

`ThreadLocalTypes.forceType` 在本层 Map 写入表达式键，值可为 null。`hasBindingFor` 从栈顶向下以 `containsKey` 判断，即使值为空也命中。`getElementType` 用非空值判断，允许继续读到外层。各自命中时按该层 prohibitCaching 决定是否禁止结果缓存。`performWithTypes` 默认禁止缓存，建立新对象并经递归保护执行。

## 依赖顺序和强连通分量

`InferenceVariable.getDependencies` 先从所有边界收集依赖。逐层取并集，去掉已收集项和当前变量，直到不再增加。自身参与捕获时，先滤掉没有捕获的依赖，再加入所属捕获右侧和同组变量。两种求解入口对这一集合的使用不同。

* `resolveOrderIterator` 为全部输入建 LinkedHashMap。只有实例仍为 nullType 的节点向同集合的依赖连边，邻接表为 LinkedHashSet。`initNodes` 以 Tarjan 输出顺序逐个合并分量并返回对应的变量列表。`resolveSubsetOrdered` 与 `prepareSubstitution` 消费这个迭代器。
* `resolveOrder` 用于 `resolveBounds` 的单轮选择。少于两个变量则原样返回。14 的快速路径从首项开始，在依赖中取首个还在列表里的项继续，已实例化、无依赖、没有可跟踪项就返回该项。再访节点才返回 null 并在 40 调 `tarjan(allNodes,1)`，只取首个分量。限制的检查发生在一次根节点遍历返回后。
* `InferenceGraphNode.strongConnect` 在 10 递增本地 index，65 递归，68 丢弃递归返回值，79 用子节点 lowlink 更新。已在栈中的节点走 107 取其 index。分量按 137 弹栈顺序收集。外层 `tarjan` 在 69 以加法合并根调用返回值。复核编号时需保留实际指令顺序。
* `merge` 以分量首项为根，依次并入其他项的值和依赖，把已合并的内部边压为自依赖，将所有指向被并节点的边改指根。没有再按变量名或源位置排序。

Rust 可对照 `crates/java/src/resolve/applicability.rs::infer_input`、`functional/mod.rs::lambda_input`、`functional/references.rs::method_reference` 和 `types/inference.rs::inference_input`。这些输入处理函数自身不能证明具有相同的忽略输出快照、分组顺序和临时类型生命周期。求界失败后是否仍能产生替换还取决于 `checkBoundsConsistency` 与回填。
