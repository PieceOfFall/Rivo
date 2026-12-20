# 从方法和调用位置选择契约

IU-263.8311.190。`JavaMethodContractUtil` 的调用位置影响结果。例见[Stream 空性](call-type-nullability.md)传入了空 call。以下位置相对每个方法的 JVM 指令。

## 选择顺序

`getMethodCallContracts(call)` 解析不到方法给空列表。方法重载的 18 先以方法和可选的 PsiMethodCallExpression 取 HardcodedContracts。其他调用类型传 null。

* 内置结果为空，走 `getMethodContracts`。
* 有内置结果时 41 取方法的 effective nullability。缺信息、50 外部来源、57 并非 NOT_NULL，均在 75 返回内置结果。
* 剩下即非外部的 NOT_NULL。78 以同一方法和空调用再取一次内置结果。第二次为空则 98 保留有调用上下文的结果。第二次非空才走方法本身的契约。此处分支不会拼接两套列表。

`getContractInfo` 对注解方法、LightRecordMethod 及 `java.lang.LazyConstant` 的实例 get 和 isInitialized 在 35 直接给 PURE，契约列表为空，显式位为假，副作用签名为 transparent。剩余情况 55 缓存在方法上。无注解则为 EMPTY，列表同样为空，纯度为假，副作用 UNKNOWN。

`StaticAnalysisAnnotationManager.getKnownContractAnnotations` 在此构建列出 `org.jetbrains.annotations.Contract` 和 `org.springframework.lang.Contract`。`findContractAnnotation` 交给 `AnnotationUtil.findAnnotationInHierarchy`，默认 skipExternal=false。实际命中后，`lambda$getContractInfo$0` 在 15 解析约束，23 取 pure 属性。仅 Boolean.TRUE 才直接在 43 取 pure 签名。其他取 mutates 文本，存在则 66 解析，只捕获 IllegalArgumentException，保留 UNKNOWN。显式位为 `!AnnotationUtil.isInferredAnnotation`。约束文本解析失败并不自动清掉纯度和副作用信息。

## 失效条件

140 经 ProjectFileIndex 判断有虚拟文件且位于库内时，161 用 JavaLibraryModificationTracker。其计数是项目根、DumbService、强制重解析、库内容重新载入四个 tracker 计数之和。在项目已初始化且文件处于 libraries scope 时，`fileWithNoDocumentChanged` 增加最后一项。还支持显式递增。非库路径 180 依赖方法本身和 MODIFICATION_COUNT。非物理元素由 CachedValuesManager 的 NonPhysicalPsiHandlerProvider 另附所属文件。

## 注解字符串

1. `parseContracts` 取默认字符串属性，49 调 `StandardMethodContract.parseContract`。文本缺失、发生 ParseException 或任一子句的形参数不同于方法形参数，都返回空列表。保留注解中的子句次序。
2. 纯空白返回空列表。33 只替换普通空格，38 按分号用 Java String.split 拆分，尾部空段按 Java 默认规则丢弃。`fromText` 在 24 找首个 `->`，缺失抛子句语法错误。左侧空串表示零个形参，非空时 72 按逗号拆。109 逐项接受 `_`、`null`、`!null`、`true`、`false`。空约束与未知约束分别有错误路径。
3. 143 解析右侧。除五个值外还支持 `fail`、`new`、`this` 和 `paramN`。`ContractReturnValue.valueOf(String)` 在 338 解析十进制后减一，接受零基 0 至 100，354 超界失败。此处没有以当前方法形参数判断返回引用是否合法。独立的 `isMethodCompatible` 才调用各返回值 validator。
4. `getConditions` 按形参顺序生成条件并移除恒 true。null、!null 以 null 为比较常量，true、false 以 true 为比较常量，后者各对中的第二种使用不等关系。`ContractValue.Condition.getArgumentComparedTo` 要求关系相符且对侧是 Argument。

## 合并与排除

`StandardMethodContract.intersect` 逐位置取一致或更具体条件。ANY 可接受另一项，NOT_NULL 与布尔项取布尔项，其他矛盾返回 null。`ContractReturnValue.intersect` 值相同或对方 ANY 时保留自身，自身 ANY 时选对方，两个不同的确定非空结果取 NOT_NULL，其他取 FAIL。

`excludeContract` 从全 ANY 模板出发，依形参次序对每个非 ANY 条件先填反值、保存一份，再改回原条件处理下一个，最后与当前契约求交并去掉空结果。`tryCollapse` 要求返回和参数数相同且恰一处条件互为否定，将该处改为 ANY，完全相同也返回 null。

`toNonIntersectingStandardContracts` 从全 ANY 且返回 ANY 的剩余空间开始。每轮将剩余与本条的交集追加到结果，再从剩余空间排除本条。参数数不同或 113、116 结果数达到 300 就返回 null。剩余耗尽提前结束，默认剩余不会作为额外契约输出。这个阈值作用于互斥化结果。

## Rust 对照

`crates/inspect/src/flow/nulls/contracts/parse.rs` 对长度超过 2048、参数超过 255 或子句超过 16 有独立预算。以 trim 处理各段，paramN 以方法形参数为限，缺少右侧 ANY 分支，并将 new、this 和 !null 都归为 NonNull。`crates/classpath/src/classfile/annotations/contracts.rs` 读取二进制属性。语法、契约来源、返回身份、解释器取用和资源上限要分别对照。
