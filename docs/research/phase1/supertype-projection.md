# 从派生类投影到父类

IU-263.8311.190。承接[成员处理](class-members.md)、[类型替换](type-substitution.md)和[共同父类](generic-lub.md)。各指令位置相对同名方法。

## 投影入口的三种返回约定

* `TypeConversionUtil.getClassSubstitutor` 先比较两声明的 PSI 等价性。等价且父声明有直接形参、派生声明没有时返回父声明的 raw 替换器。其余等价情形原样返回派生替换器。不等价转入可空查询。
* `getMaybeSuperClassSubstitutor` 调 `JavaClassSupers.getInstance()`，用派生类的 resolve scope。查询缺失可以返回 null。
* `getSuperClassSubstitutor` 对无形参的顶层父类直接给 EMPTY。其他若可空查询失败，先调用 `reportHierarchyInconsistency`，继续返回时使用 EMPTY。类类型重载先 resolveGenerics。

`JavaClassSupersImpl.getSuperClassSubstitutor` 对 Object 在 43 给 EMPTY。父方为推断变量时 61 取下界列表，为普通形参时 80 取合成下界。144 按顺序处理非空下界，首个非空替换即返回。`processLowerBound` 遇类类型且声明 equals 派生类时直接用派生替换器，否则以该界解析出的替换器在 88 查缓存，103 与派生替换器复合。交集在 153 逐项取首个可用结果，捕获在 192 转向上界。

仍未解决且派生类为形参时在 182 走 `processTypeParameter`。PSI 等价返回 EMPTY，已访问过返回 null。按 extends 列表递归，遇到普通声明则在 126 查缓存，141 结合原始派生替换器。普通派生类在 193 直接查缓存。缓存结果为空即返回 null，存在且派生替换器相对派生类是 raw 时重建父声明的 raw 替换器，否则复合。

## 普通父类表

`ScopedClassHierarchy.getHierarchy` 对匿名类每次新建。其他在 40 给类对象附加 CachedValue，其值是以 GlobalSearchScope 为键的 ConcurrentFactoryMap，失效依赖 `PsiModificationTracker.MODIFICATION_COUNT`。一个作用域对象内分别有普通父类表、捕获后的直接父类列表和按 LanguageLevel 分开的成员替换表。

`getSuperClassSubstitutor` 首次从派生类与 EMPTY 创建的类型开始，在 77 用 `visitType` 深度优先。解析不到、Object、遇到已有键都停止该支。按限定名哈希，有限定名时比较限定名，无限定名才比较 PSI 等价。50 先存解析结果，随后对匿名基类、extends、implements 依次访问。当前类型为 raw 且父类型为类时取父 raw，否则 124 用当前替换器替换。137 按请求作用域纠正，157 递归。82 检查栈戳允许缓存才写入表，即使不能保存也会使用本次表查询。

命中同一声明对象直接返回替换器。同名但非同一对象时，156 调 `mirrorSubstitutor(请求类,缓存类,缓存替换器)`。其 28 遍历缓存类形参，33 遍历请求类形参。逐对在 98 用请求形参查缓存替换器，103 以缓存形参为键写入答案。请求形参提前用尽就在 63 返回缓存类的 raw 替换器。缓存形参先耗尽则停止。这两个参数的位置直接按 aload 和调用顺序核实。

## 捕获后的成员表

`getImmediateSupersWithCapturing` 缺值时在 9 取栈戳，21 以 hierarchy 为递归键。重入未得到列表则 44 返回空列表，46 决定是否保存正常结果。`calcImmediateSupersWithCapturing` 校验声明和每个直接父类型，58 按范围纠正，80 以当前声明作上下文捕获顶层通配符，111 要求解析目标存在且处于范围中。结果为空且原 extends 列表非空，170 再尝试该范围内的 Object。

`calcAllMemberSupers` 每个语言级别从当前声明和 EMPTY 出发。首次看到某个类时记录替换器并递归 `PsiClassImplUtil.processSuperTypes`。该方法在 106 调 `obtainFinalSubstitutor`。当前类为 raw 时以候选类的 raw 替换器合入当前替换器。否则先用指定语言级别和候选替换器造类类型，套用当前替换器，有类类型结果就取其解析替换器，其他保留候选替换器。117 交给处理器，返回 false 仍遍历其他直接父类，最终汇总是否继续。`skipInvalid` 遇取消重新抛出，其他异常记录后跳过。

## 同名声明的作用域纠正

`PsiClassImplUtil.correctType` 受 `java.correct.class.type.by.place.resolve.scope` 控制，`intellij.java.psi.impl.xml` 默认 true。`TypeCorrector` 为这次映射维护 IdentityHashMap。零实参且解析替换器正好是 EMPTY 时 63 尝试纠正，目标为空或同一对象就复用。常规访问遇已纠正类型、作用域相同就复用，不同则取原委托重做。找不到类、LightClass 或 114 映射为空时保留原类型。

`PsiSuperMethodUtil.correctClassByScope` 要求限定名、真实文件视图、非隐式类文件和虚拟文件。97、107 都不属于源码或库时保留。126 以限定名和目标范围重新 `findClass`。若映射有虚拟文件且原文件模块非空、与映射文件模块相同，170 保留原类。否则 173 返回映射结果，允许缺失。

`PsiCorrectedClassType` 以新范围和映射声明作解析，文字、上下文和空性继续取委托。`CorrectedResolveResult.getSubstitutor` 惰性计算。`mapSubstitutor` 对两声明的直接形参数量不等时，原声明无形参则 41 给目标 raw，其余保留原替换。数量相同只处理原 map 存在的键，按位置映射，显式 null 仍写入，递归映射失败在 147 放弃整次映射。新声明为 static 时到此停止。外层仅一侧存在则回原替换，两侧都有在 274、277 递归合入。

## 复合和 Rust 对照

`JavaClassSupersImpl.composeSubstitutors` 按 `typeParametersIterable` 遍历目标类，仅处理内外至少一份 map 含有的键。先用 inner 获取形参类型。90 允许捕获且解析为另一个形参时在 128 对它用 outer 做 bounds promotion。若 inner 空性不等于 UNKNOWN，外侧仍指向该形参则保留原使用空性，否则 184 按实例类型合成。其余路径直接对 inner 类型应用 outer。最终以 PSI_EQUIVALENCE 构造新映射。

`crates/java/src/resolve/types.rs::lineage_with` 按层遍历且按 SymbolId 去重，层间有 64 个输出的预算判断。`types/inference.rs::projected_super` 对同名直接返回，其他查 signature_lineage 和平台签名视图。这里应逐消费者区分普通投影的深度优先首录、直接父类捕获与成员语言级别缓存，另核对作用域内同名声明的处理。尚未验证真实请求会选择哪条具体分支。
