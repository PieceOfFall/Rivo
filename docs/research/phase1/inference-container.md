# 推断使用哪个调用的约束

IU-263.8311.190。接 [MethodCandidateInfo](method-applicability.md) 与 [具体性检查](method-specificity.md)。方法内偏移均取同构建 javap。`PsiResolveHelperImpl.getInferenceHelper` 按语言级别至少 8 选 PsiGraphInferenceHelper，低版本交 PsiOldInferenceHelper。这里先展开图推断路径。

## 四种图入口

* 按方法形参和表达式推断，类型形参数为零直接给 partialSubstitutor，否则交 `InferenceSessionContainer.infer`。单类型参数入口有 parent 时组一项走这条路径，缺 parent 时独立建会话，以无方法、非变长初始化表达式后 infer，再用结果替换该类型参数。
* 两组类型数组方式，没类型参数直接 EMPTY。创建会话时先 initBounds，逐项先把现场替换作用到右侧，再对左和已替换的右代入推断变量，均非空时登记 TypeCompatibilityConstraint(左,右)。入口依次扫描左右输入，出现代入推断变量后非 proper 的类型才真正 infer，否则 EMPTY。
* `getSubstitutionForTypeParameter` 任一为 void、参数不是类类型、实参 null 都给 PsiTypes.nullType，双方是数组时先递归剥一层。参数类不是类型参数且实参不能接收参数的 raw 类型也给 nullType。逆变位置的左右为形参、实参，其他相反。会话采用指定类型参数所有者的整组形参，无所有者才单项。两侧和指定参数所有 extends 类型代入后都 proper 时返回 nullType，否则 infer 后取该参数的值。
* 比较泛型方法具体性的独立会话不走容器，见[双向推断](method-specificity.md)。

## 顶层选择与缓存

`InferenceSession.getArgumentList` 对 PsiCall 取参数表，匿名类向父递归，其他 null。容器入口只在 parent 为 PsiCall 且当前实参表不在 overload 栈时，87 在 ourGraphGuard 保护下找顶层调用。parent 是表达式且自身非 poly 时不给顶层，其余交 `LambdaUtil.treeWalkUp`。

1. 首次向上找列表、lambda、条件、switch、赋值、块、调用。到调用或赋值边界停止。进入代码块时须位于上层 lambda 的某个返回表达式内且该 lambda 没有临时类型绑定。条件或 switch 不是 poly、遇已有绑定的 lambda 都截断。
2. 从该位置向外取调用，不跨变量、方法、赋值、强转。要求外层调用的实参表包含该位置、该表不在重载检查中、所处 lambda 没有临时绑定。更新 top 后若外层调用不是 poly 表达式就停止，保留该 top。否则再找列表、lambda、赋值或代码块。最终 top 或其实参表为空则返回 null。
3. 有顶层时，100–128 检查**整个** overload 栈为空、diamond guard 为空、策略等于默认。满足时 154 以顶层调用为宿主缓存，依赖 PsiModificationTracker.MODIFICATION_COUNT。首算 currentMethod 参数传 null。若缓存已记录当前 parent 对应的子会话但其中缺任一个请求类型参数，247 带当前候选重新推断。不符合缓存条件时 137 直接重算。
4. `startTopLevelInference` 先问 `PsiDiamondType.getDiamondsAwareResolveResult`。带可用菱形语法且唯一类型元素是 diamond 的 new 取静态工厂，缺工厂给 EMPTY。枚举常量需有声明类和实参表，使用该类类型 resolveConstructor。其他调 resolveMethodGenerics。结果不是 MethodCandidateInfo 时不给会话。否则以顶层调用为键进入允许局部记忆的 ourGraphGuard，使用顶层方法的形参变量和现场替换建会话，另存传入 currentMethod，按顶层候选变长位初始化并执行。
5. 顶层会话存在且 277 的 inferNested 成功，289 直接给子替换。如果有会话但未拿到子替换，308 独立推断且强制禁止缓存。若有普通顶层方法调用但建立会话返回 null，340 仅在新会话上 prepareSubstitution。没有顶层等其余情况 362 独立推断，初始不强制禁止缓存。独立路径使用原 partialSubstitutor、当前候选方法和变长位。

## 恢复子会话

`registerNestedSession` 按 session.context 存放，合入对方的所有嵌套会话。针对返回调用的重载先查实参的父调用是否已有替换。没有才调表达式兼容化简，在产生不同会话时注册并向父传播变量和还原名字映射。之后把上下文位于返回表达式下的变量标入 nestedSessionVariables。

`inferNested` 遇到顶层已有错误且当前不在重载检查，65 直接失败。否则 createState，76 按 parent 查初始状态。命中则从状态复制会话和父策略，112 带初始替换执行 collectAdditionalAndInfer。复用边界如下。

* `replaceVariables` 先为顶层每个推断变量按原上下文、声明、名字新建对象，复制 thrown 标志和 ORIGINAL_CAPTURE。建立旧到新的统一映射后再转写所有类型的边界，不在此时触发 incorporation。
* 每个嵌套上下文保存 InitialInferenceState。收集新变量，用原会话替换 map 的值是否含原变量类型来恢复对应的声明到新变量映射。捕获列表中的变量数组、捕获类类型也转写。保留现场替换和 erased。已有实例化且不为 nullType 的顶层变量给初始替换赋值。新容器查嵌套替换时优先本轮已建会话，再查初始状态，才回到调用者提供的默认值。
* 找不到当前状态，跳外层括号，从 return 回到 lambda，可再越过条件表达式。向外寻找 lambda 的父调用，193 查它的初始状态。若有，要求此 lambda 是某个实参的后代、菱形感知解析得到方法且有参数。323 先恢复外层调用再 333 递归找当前子调用。无该层状态则继续向外，缺必要结构或无法恢复返回 null。

## 会话执行和失败

`performGuardedInference` 在未被要求禁止时再检查任意重载检查、父不是普通方法调用、33 的 multiResolve(false) 长度非一，任一成立即禁止缓存。65 在 ThreadLocalTypes 中执行 doInfer，然后 prepareSubstitution。finally 将已有错误按换行合并交候选、传回 erased 标志，清临时绑定。

`doInfer` 首轮 repeatInferencePhases 失败在 17 返回。无候选、无实参列表或该列表正在重载检查都跳到 268，275 尝试 resolveBounds。其他情况对返回非空非 void 的 poly 调用在 106 取目标，目标空且同时有错误则 124 返回，有非 void 目标才 180 注册返回约束。184 第二轮失败且父已有临时类型绑定时 197 返回，失败无绑定时仍到 268。第二轮成功、有形参和实参数组、父未绑定才 256、264 收集并处理额外约束。最后 275 解界。

即使 doInfer 提前返回也会进入 prepareSubstitution。按依赖顺序遍历，尚为 nullType 的变量在未找到首个一致性错误时尝试检查，随后给声明形参写回其自身类型，返回现场替换。不能把一个非空替换当成求解全部成功。

`76d1a4b` 的 `crates/java/src/resolve/applicability.rs::infer_input` 按参数名字、数组维度和装箱在 Bindings 中首次写入，递归访问泛型实参。`types/inference.rs` 另处理捕获与上界，`diamond.rs` 另收集目标和实参约束。需区分普通参数映射、外层会话和重载检查期间的临时绑定。
