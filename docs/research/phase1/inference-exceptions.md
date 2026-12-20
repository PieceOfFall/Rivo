# throws 怎样变成推断约束

IU-263.8311.190。`InferenceSession.collectAdditionalConstraints` 向 [额外约束集合](inference-inputs.md) 加 `CheckedExceptionCompatibilityConstraint`。异常工具同名类取 `com.intellij.codeInsight.ExceptionUtil`，由 reduce 的 628 调用描述符确认，参数是 PsiElement 数组。

## CheckedExceptionCompatibilityConstraint.reduce

1. 非 poly 在 4 的判断后直接成功。括号使用内部表达式建同类约束，条件表达式为两个存在的分支分别添加。后续只展开 lambda 和方法引用。这里没有单独遍历 switch 的 reduce 分支。
2. 非函数式目标、无有效函数方法分别在 185、251 记错并失败。lambda 在 209 取 ground target 时跳过显式参数的最终赋值检查，方法引用在 216 取普通版本。按接口方法得到替换。
3. 隐式 lambda 或非 exact 方法引用在 373 要求每个替换后的形参都是 proper。所有 lambda 和非 exact 方法引用在 457 还要求返回已 proper。分别在 398、482 登记尚未推断出参数或返回类型的错误。精确方法引用跳过这两项。
4. 接口 throws 逐项先应用接口替换再代入会话变量，555 分出 non-proper。lambda 取 body，方法引用取表达式本身。body 非空时 628 取未处理异常，另过滤继承 RuntimeException 或 Error 的类型。
5. 如果所有预期异常都 proper，696 对每个实际异常要求存在可接收它的预期类型。首个不满足在 721 记录 unhandled.exception 并失败。若有未定预期类型，先用已知类型检查，对没有覆盖的每个实际异常，832 与**每个**未定预期类型建立 StrictSubtypingConstraint(预期,实际)。893 把直接对应本会话推断变量的未定类型标为 thrownBound，即使实际异常表为空也做这一轮。

## 实际异常从哪里来

`ExceptionUtil.getUnhandledExceptions(PsiElement[])` 用 `ExceptionUtil$1` 前序遍历。visitElement 在 13 对当前项调用 getOwnUnhandledExceptions 再递归。类不下降，lambda 与方法引用须本身在传入根数组内才下降。`addException` 对非空类型从后往前扫，有旧项可接收新类型即停。新类型能接收旧项就移除旧项，走到底才追加。因此该列表保留覆盖范围较广的类型。

| 当前 PSI | 实际路径 |
|---|---|
| 枚举常量 | resolveMethod 成功，用该方法、常量和 EMPTY 替换 |
| 方法引用 | advancedResolve(false) 成功且为方法，用名字节点为检查位置、按需取结果替换 |
| 调用 | 走下节的多声明合并 |
| throw | 跳括号。引用 catch 参数时用精确 catch 类型，否则用表达式类型。析取逐项展开，捕获取类上界，排除 unchecked 和已处理 |
| 资源声明 | 查 close 的异常并核对处理位置 |
| 模板表达式 | JDK_21_PREVIEW 取处理器各类分量对应 `java.lang.StringTemplate.Processor` 的第 2 个类型实参，捕获取上界，过滤非类、unchecked 和已处理。其他级别走调用路径 |

最终的引用类型数组分支对每项应用替换，eliminateWildcards(false) 后按使用点 resolveScope 校正，仅对类类型继续。异常类未解析或已解析且不是 unchecked，并且 getHandlePlace 恰为 UNHANDLED 时才收。带方法和延迟替换的重载还先判数组 clone。该判定要求声明为 Object.clone、传入节点本身为方法调用或方法引用且限定表达式为数组。不能假定传入名字节点时也成立。

## 相同签名的多个目标

`getUnhandledExceptions(PsiCall,top,skip)` 在重载检查中直接空。取 diamond 感知结果，非方法、命中 skip、没有 throws 均空。模板找其处理器类型各分量中继承 Processor 的类，对每个不同于原方法的同签名方法，若声明类和继承替换存在就收。普通方法调用除数组 clone 外，186 在 `getMethodCallTargets` 使用 MethodResolverProcessor 和 setupAndRunProcessor(...,false)，读取 **getResults 原列表**。

只有其他 MethodCandidateInfo 且方法对象不同、签名相等、非 private、不是主方法的父方法，并且无需推断适用性或确实适用才保留，取 getSubstitutor(false)。设置失败返回空的附加目标表。主方法在 217 先 collectSubstituted。对每个其他目标，任何一个没有声明 throws 就给空。否则 306、309 逐个交集处理。333 再过滤已处理者。

* `collectSubstituted` 先替换和按范围校正，保留类类型，也接收捕获通配符的类上界和普通通配符的类 extendsBound。
* `retainExceptions` 对每个旧类型，72 若新表中的类型可接收旧项则保留并停查本项。88 反向可接收且两者 unchecked 位相同时把较窄的新项加入 replacement。没有找到覆盖者才 125 删旧项。135、143 对原表先 removeAll(replacement) 再 addAll(replacement)。中间表没有按名字排序或统一去重。
* 资源关闭先按 `PsiTypesUtil.getClassTypeComponents` 枚举，`PsiUtil.getResourceCloserMethodsForType` 在 librariesScope 找 AutoCloseable，用 JavaClassSupers 检查继承映射。只在接口自身恰一个 close 时向资源类按签名含父类查找。每个可求替换的声明都参加上述交集，有一个无 throws 直接空。没有有效结果时上层按空表处理。

`76d1a4b` 的 `crates/java/src/resolve/exceptions/calls.rs::inherited_throws` 对源码声明、平台父类和 Object 有自己的恢复逻辑，多个平台结果不同时可给 None。`resource_exceptions` 和 `exceptions/variables.rs::bind_throws` 分别处理资源和泛型替换。这里应分开核对候选声明、交集、处理位置和添加到推断会话的约束。
