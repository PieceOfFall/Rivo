# MutationSignature 的来源与使用

IU-263.8311.190。与[调用契约](method-contracts.md)及[内置表](builtin-contracts.md)相接。偏移按方法计。

## 四种状态

UNKNOWN 是 kind=MUTATES_ANYTHING 的单例，PURE、TRANSPARENT 也分别有单例，三者的 this、io 位为假且参数位数组为空。OTHER 才能携带具体变更。`isPure` 接受 PURE 和 TRANSPARENT，`isTransparent` 只接受后者。`preservesThis`、`preservesArg` 先排除 UNKNOWN。`mutatesAnything` 只看 this、io 和参数位，因而它对 UNKNOWN 的返回不能证明无副作用。`alsoMutatesThis` 对 UNKNOWN 或已有 this 位原样返回，纯方法转成仅改接收者的实例。`alsoMutatesArg` 若该位未设置就复制并扩充数组，构造 OTHER。

## 解析和校验

`parse` 整串 trim 后为空在 21 给 UNKNOWN。其余按逗号分割再对每项 trim。this、io 分开置位，param 表示第一个参数，paramN 在 150 用 Integer.parseInt，157、165 只拒绝小于 0 或大于 255 的值。按 N 扩数组，208 减一、210 写位。**零经过前两处检查仍会用下标 −1**，调用者仅捕获 IllegalArgumentException，不能把这条指令路径归为普通未知标识。空片段忽略，其他未知标识抛 IllegalArgumentException。

`checkSignature` 另检查静态方法不得改 this、数组长度不超过声明参数数、被修改的参数不是不可变类型。`JavaMethodContractUtil.getContractInfo` 读取 mutates 时直接调 parse，两条入口需要分开。`mutatedExpressions` 按实参顺序输出选中的表达式，范围上限取位数组长度与实参数的较小值，变长调用一侧用实参数减一。this 位为真且有有效限定符时将其置于最前。

`ClassUtils.isImmutable` 接受非 nullType 的 primitive，其他先解析类。record、内置集合成员、全名以 `com.google.common.collect.Immutable` 开头且不以 Builder 结尾的类先通过。内置集合包括八种 primitive 包装类及 String，java.awt 的 Font、BasicStroke、Color、Cursor，java.math 的 BigDecimal、BigInteger、MathContext，FileLock、Charset、File、Inet4Address、Inet6Address、InetSocketAddress、URI、URL、Locale、UUID、Pattern、ZoneOffset。`JCiPUtil.isImmutable` 再查项目的不可变注解，启用文档检查时先按文件缓存是否有 Immutable 标识符，再查类文档的 `@Immutable` 标签。最后一条要求类为 final 且 getAllFields 中每项都非静态、final、类型为 primitive 或规范名在内置集合。

## 调用处

`fromMethod` 对缺方法返回 UNKNOWN，否则取 ContractInfo 的副作用签名。`fromCall` 缺调用也为 UNKNOWN。

* 方法已解析且非默认构造器，38 先查 `SpecialField.findSpecialField`。依内置字段项次序用 isMyAccessor 找首项。包括数组 length 字段、String 的零参 length、Collection 或 Map 的零参 size、八种包装类各自的零参拆箱、Enum 的零参 ordinal。命中返回 PURE，其余 58 用 fromMethod。
* 未解析或默认构造器，仅 new 表达式继续。数组创建 95 为 PURE。其他须实参表存在且为空、类引用可解析。逐层看声明的非静态、有初始化器的字段，246 取 detached initializer 去括号后必须是字面量。任何非静态初始化块在 339 使结果为 UNKNOWN。找到空参构造器在 394 用 fromMethod，否则沿 getSuperClass 并防环，没有可用构造器为 UNKNOWN。

## 内置纯度和泄漏的使用限制

`DefaultInferredAnnotationProvider.getHardcodedContractAnnotation` 对 `org.assertj.core.api.` 下除 AbstractThrowableAssert 外的类直接在 44 取 pure。其余 53 以空 call 查内置契约，非空才 73 使用 `HardcodedContracts.getHardcodedMutation`。后者对缺类、缺限定名、Objects.requireNonNull 的双参且第二形参规范文本含 Supplier、System 均给 unknown。remove、add 名称先判仅改接收方。Arrays 只对 binarySearch、spliterator、stream、equals、deepEquals 给 pure，其他改首参。Queue.poll 和 Deque.pollFirst、pollLast 的零参实例改接收方。其余命中这条调用链的给 pure。不得把这项默认值套到没有内置契约的所有方法上。

`isKnownNoParameterLeak` 对显式 public 单参 Collection 或 Map 构造器，另要求所属类全名以 java.util. 开头并继承 Collection 或 Map。还认 Collection 的 addAll、removeAll、retainAll(Collection)，List.addAll(int,Collection) 和 Map.putAll(Map)。`isKnownNoQualifierLeak` 用 `ConsumedStreamUtils` 的组合，包括会标记消费的 BaseStream 操作、close、onClose、parallel 和 sequential。这个构建的消耗方法名常量在静态初始化 154 为 `nonMatch`，按字节码保留拼写。

Rust 相关路径为 `crates/inspect/src/flow/nulls/contracts/mod.rs` 的参数及路径修改、`crates/classpath/src/classfile/annotations/contracts.rs` 的二进制属性。这里仍需把副作用签名、保留性、限定符或参数是否泄漏与解释器的实际失效动作逐项对应。
