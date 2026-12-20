# 泛型推断在何时接受哪些实参

IU-263.8311.190。上游 [会话容器](inference-container.md)。以下追 `InferenceSession`、`InferenceVariable` 和输入约束，数字为方法内偏移。

## 初始化、替换和依赖

1. `initOrReuseVariables` 对零参数交空数组。按声明参数从 inferenceSubstitution 查类型，解析为推断变量的项按输入顺序收集。完全没有才新建，部分命中报错，期望全有或全无。
2. `initBounds` 第一轮按声明顺序创建变量，以传入上下文和声明为身份，名字在会话 context 非空时追加其 hash 的非负绝对值。145 维护声明到推断变量类型的替换，169 维护反向名字映射，变量放 LinkedHashSet。每个变量标记 fresh，实例化初值为 PsiTypes.nullType()。
3. 所有变量已存在才遍历各自 extends 列表。界先代入现场替换再代入推断变量。288 判是否 proper，305 不分是否 proper 都加 UPPER。没有任何 proper 上界才在 343 再加声明自身 resolveScope 的 Object，即使已有相互依赖的上界。
4. `InferenceVariable.addBound` 排除类型直接解析到自身。按 InferenceBound 维护列表，Java null 转 PsiTypes.nullType()。41 找旧位置，只有指定 incorporationPhase 且已有相等类型才比较可空性。相同则不改，不同在 128 对 LOWER 用 join、138 对其他用 meet，替换旧项后 169 通知。其余直接追加，若有 phase 则 75 通知。初始化传 null phase，不能先按集合去重。getBounds 返回副本或空表。
5. `collectDependencies` 的 null 类型直接 true。其他类型经 visitor，普通类型和已捕获通配符直接 true。数组看组件，普通通配符看 bound。类类型若命中**本会话集合中的推断变量**，未传集合时返回 false，传集合时加入并继续。其他类按泛型解析结果递归调用每个类型形参的非空替换。末端无集合返回访问结果，即 isProperType，有集合返回集合是否非空。两个调用约定不同。
6. `getDependencies` 从所有边界取直接依赖，再分轮加入传递依赖，扣除已见和自己。非捕获变量到此结束。捕获变量先删非捕获依赖，再合并捕获关联。不能用普通类型参数出现关系推导全部求解顺序。

## 初始表达式和 throws

有方法时 `initThrowsConstraints` 对声明 throws 的每个引用类型代入推断变量，若直接解析为本会话变量，49 标记 thrownBound。`initExpressionConstraints` 仅形参非空时遍历实参，要求非空且位置在表内或允许变长。51 判 pertinent，取对应形参类型，按候选形式对省略号取组件或数组，应用现场替换。方法对现场为 raw 时擦除。断言类型非空。114 排除正被重载检查的函数式树，139 加 `ExpressionCompatibilityConstraint(实参,代入推断变量的形参,true)`。

### isPertinentToApplicability

* lambda 至少要有显式形参类型，方法引用至少要 exact。存在方法并且满足上述之一时还有进一步限制。跳过外层括号，若在实参列表内，优先把有类型参数且调用未显式给类型实参的方法作为 owner。否则若构造器对应有类型形参的类，且 new 使用 diamond，则 owner 为类。
* 找到 owner 后，按 LambdaUtil.getLambdaIdx 查包含该表达式的实参下标。超过末项才取最后变长组件，否则按位取声明类型。181 若其为这个 owner 自身的类型参数就排除，通配符递归看 bound，所有者按等价判断。嵌套在 lambda 体或不跨方法的 lambda return 内，且有 expectedReturnType 时，233 同样排除目标为本方法类型参数。
* 显式 lambda 还要递归检查全部返回表达式，295 传函数式接口返回类型。无上述专用上下文才用显式与精确位自身。括号递归，条件表达式两臂必须都 pertinent。这里递归用二参数重载，不带 expectedReturnType。其他情况返回 true，该方法没有单独遍历 switch。
* `ignoreLambdaConstraintTree` 枚举 MethodCandidateInfo.ourOverloadGuard.currentStack，取每项向上最近的 PsiFunctionalExpression（含自身），与当前 arg 同一对象才忽略。

## 第二轮额外约束

`doInfer` 的触发条件见[会话执行](inference-container.md)。待处理 LinkedHashSet 与忽略 HashSet 分开。

1. `collectAdditionalConstraints` 去实参括号，先按实参所在调用找嵌套替换，无则取当前 inferenceSubstitution。将其作用于已按实参位置和现场替换算出的形参。结果为空跳过。构造表达式兼容约束。
2. 函数式表达式命中重载树忽略条件，或本约束的输入变量与任意已忽略输入输出约束的输出有交集，111 将其放入忽略表，本项不再处理。其余在 123 检查相关性，**非 pertinent** 才 133 补表达式兼容。无论是否 pertinent 都 152 增加受检异常兼容。
3. 若实参为调用，按 diamond 感知方式取候选，方法存在且调用为 poly，则 227 向其参数递归。被调方法非构造时用解析候选现场替换，否则退到 currentMethod 的替换或 EMPTY。变长位是两侧候选变长的或，此递归传入的 currentMethod 为 null。缺列表、方法或形参不递归。
4. 若实参为 pertinent lambda，295 从 ground target 取接口返回类型。是否需要额外约束取决于初始替换后的形参是否仍含推断变量。接口返回非空，且非 void 或无需额外约束时处理各返回。括号、条件两臂及 switch 结果分别展开。遇调用时，需要额外约束则只深入可识别的 poly 调用，否则在容器注册嵌套返回调用。内层非忽略 lambda 以当前 erased 位决定下一层是否需要约束。

`76d1a4b` 的 `crates/java/src/resolve/applicability.rs` 在 try_invocation 中逐位置绑定和校验，`resolve/functional` 处理函数式上下文，`types/inference.rs` 单列捕获及读写界限。对齐时应以当前会话、变量、边界方向、临时目标和约束是否被延迟作为独立事实。约束自身的化简与求解不会由这个输入列表自动确定。
