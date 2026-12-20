# 源码方法的推断顺序

IU-263.8311.190。[默认推断提供器](inferred-annotations.md)的源码路径进入 `JavaSourceInference`。方法上的 `getInferenceData` 仅支持 `PsiMethodImpl`，其余取 UNKNOWN。按方法对象缓存，依赖方法本身及 PSI 全局修改计数。空性、可修改性、契约、副作用和非空参数位图由同一份数据供给。

## 模式先于索引

* `getInferenceMode` 在 10、20、30 排除编译声明、虚拟文件处于库源码、abstract 或 native。44 静态方法直接启用。55 检查可覆写性。
* 不可覆写方法在 133 排除未使用的匿名类方法。仅在包含类为匿名类时判这个条件。若匿名类在 new 下，向上越过括号后是变量且有父签名，视为使用。其他情况遍历匿名类的 `PsiReferenceExpression`，有指向该方法的引用就保留，无引用禁用。
* 可覆写方法的所属类必须是局部类，或是 private 且不是接口。`PsiUtil.isLocalClass` 接受代码块内声明语句下的类，嵌套类向外看局部或匿名类。113 以所属文件的 `LocalSearchScope` 查直接子类，116 没有首项才完全启用。资格不符或找到子类时只推断参数。`canInferFromSource` 只认可完全启用。
* `infer` 对禁用及仅参数且无形参给 UNKNOWN。44 取 `ContractInferenceIndexKt.getIndexedData`，没数据同样退出。65 取非空参数位图。仅参数模式若位图空给 UNKNOWN，否则只保留位图。`inferNullability(PsiParameter)` 排除基本类型、无参数表和非源码方法，按形参序号查位，只给 NOT_NULL 或 UNKNOWN。

## 完全启用后的计算

`infer` 112、119、126、146 依次求返回空性、可修改性、变更签名、契约。判定契约中参数是否非空时，显式空性信息优先，有信息则只认 NOT_NULL，缺信息才取索引位。166 检查保留下来的契约，若空性是 NULLABLE 且存在返回 null 的条款，返回空性改为 UNKNOWN。

1. `findNullability` 缺返回类型或基本类型取 UNKNOWN。显式空性优先。`findMutability` 缺返回类型或 `ClassUtils.isImmutable(type, false)` 为真也给 UNKNOWN。两者其余情况读 `MethodReturnInferenceResult`。`findMutationSignature` 读 `PurityInferenceResult`。缺对应数据给各自的未知值。
2. 三者和预契约展开均用同一 `INFERENCE_RECURSION_GUARD`，以方法为键且不在该保护器内记忆结果。重入得到 null 时取各自未知值或空契约。恢复表达式失败交 `ContractInferenceIndexKt.handleInconsistency` 并抛出。
3. `findContracts` 在 38 以 `skipExternal=true` 沿声明层级查[显式契约](annotation-lookup.md)，命中在 51 解析后直接返回。其余在 84 保护下依次拼接预契约转换结果，空或 null 给空表。135 仅当总数等于二，166 才尝试一次 [tryCollapse](method-contracts.md)。成功取单项，再在 188 进入后处理。
4. `postProcessContracts` 在 49 对存在且非基本的返回类型将布尔契约值改为 `!null`。62 过滤，拒绝非空形参被约束为 null 的项。已知返回非空时拒绝恰为 `!null` 及 null 的值，这里用 equals，未扩大到所有必非空的返回值。返回可空时拒绝条件全为任意且保证非空的条款。最后调用方法兼容性检查。保留顺序，超过十条记 debug，99 取前十。

`ContractReturnValue.isMethodCompatible` 对相应 validators 全部要求无错。与生成错误说明时只找首个错误有区别。

| 返回值 | 需要满足 |
|---|---|
| fail | 不加限制 |
| 任意 | 非构造器 |
| null、!null、new | 非构造器且返回类型不属于基本类型 |
| true、false | 非构造器且原始返回类型是 boolean |
| this | 非构造器、非 static、非基本返回，返回类型是 PsiClassType，有包含类，其类型的 `isConvertibleFrom(returnType)` 成功 |
| paramN | 非构造器，零基下标存在，若有返回类型则 `returnType.isConvertibleFrom(parameterType)` 成功 |

## Rivo 的静态差异

对照 `crates/java/src/navigation/java_doc/expressions.rs` 的 `inference_mode`、`unused_anonymous_method` 和 `post_process_contracts`。当前模式按方法标志、所属类类别及修饰符分支，该函数中没看到局部或私有类限定在本文件的直接子类搜索。后处理先装箱，再循环找可合并的任意一对直到不再变化。IDEA 在装箱前仅对恰好两项尝试一次。装箱可能抹掉 true 与 false 的区别，多于两项时也可能改变剩余条款数和截断位置。两边都有前十项限制。Rust 该过滤函数没有接收方法签名，基本类型过滤覆盖了部分规则，尚需沿上游核实其他 validator 的等价位置。

以上是分支和次序的静态对照，未据此判定公开请求已触发。轻树数据、预契约展开、返回与副作用证据，以及继承搜索的执行器是独立依赖。
