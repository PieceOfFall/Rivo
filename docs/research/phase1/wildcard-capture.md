# 通配符如何捕获及保留空性

IU-263.8311.190。`PsiUtil` 的顶层捕获用于[边界检查](inference-bounds.md)、成员类型和类型比较。这里创建的是 PSI 捕获类型。[推断会话的捕获](inference-incorporation.md)另有变量组、约束和生命周期。数字为各方法指令偏移。

## 顶层捕获的两遍替换

`captureToplevelWildcards(type,context)` 对非类和解析失败返回原对象。有变更则把原类型空性加回结果。`captureTopLevelWildcards(ClassResolveResult)` 用得到的类本身作上下文，有变更才重做 resolveGenerics。两者均调用 `getSubstitutorWithWildcardsCaptured`。

1. 42 按 `typeParametersIterable` 遍历，77 从原替换器取实参。通配符在 104 以原通配、上下文和该形参建立捕获，107 写进捕获替换器。捕获初始上界是该作用域的 Object。替换器对象身份没变则 124 返回 null，外层保留原结果。
2. 129 第二次遍历，164 仍从原替换器确认通配符。首次遇到时复制原映射。203 从刚建好的捕获替换器取出对应对象，239 把完整捕获替换器传给 `captureUpperBound`。返回非空才在 253 改上界。262 把捕获对象放入最终映射，296、301 重建替换器与类类型。
3. `PsiCapturedWildcardType.captureUpperBound` 的初始界为原通配符的界，super 则为空。对声明的 extends 界在 83 做 `substituteIgnoringNullability`。原界与替换界都是数组且 110、120 两个方向均不可赋值则跳过。替换到另一个捕获时顺着其内部上界检查，170 遇到同一捕获对象则 174 返回 null。首个有效界直接采用，其他在 205 经以通配符为键的递归保护求 [GLB](generic-lub.md)。

## 身份、上界和下界

`PsiWildcardType` 无界且无上下文时以 manager 缓存，有上下文时新建。缺少 extends 界用当前作用域 Object，缺少 super 界用 nullType。`equals` 允许无界与显式 extends Object 相等，其余比较方向和界。方向判断 `isExtends` 和 `isSuper` 都要求实际有界。

`PsiCapturedWildcardType.equals` 在 33 要求上下文 PSI 等价，任一为 super 时还要求通配符相等。上下文本身不是形参时 96 要求形参等价。形参存在时 126 以 context 作递归键比较内部上界，返回 null 或 true 均在 148 接受，余下按通配符相等判断。哈希由上界与上下文构成。`withNullability` 复制捕获并保留当前内部上界。

`getLowerBound` 仅 super 使用原界，其余用 nullType。`getUpperBound(boolean)` 对没有形参的 extends 在 60 直接取通配界。否则 61 检查保护栈为空且入参允许捕获，满足时 79 再捕获内部上界。原通配有界则 109 对空性求 meet。无界且书写点不在默认非空作用域时，147 与 UNKNOWN 做 intersect。

捕获点和书写点的默认非空判断分开缓存。捕获点用 context 查默认 TYPE_USE 是否 NOT_NULL。书写点为模式类型时返回 false，缺少通配上下文时用捕获点，否则查通配符自己的上下文。`getNullability` 首次计算后缓存在对象中。extends 取原通配的空性，其他只在捕获点默认非空时继承值上界的空性，其中 super 取内部上界。`getCaptureConvertedNullability` 对 extends 先解除继承，形参存在则与同样解除继承的形参空性求 meet。

## TypeNullability 与来源

`TypeNullability` 的相等和哈希包含枚举值及 `NullabilitySource`。非 UNKNOWN 不允许来源 NONE。`isUnknownNullability` 只看枚举，`equals(UNKNOWN)` 还要求来源为 NONE。

* `inherited` 默认把来源包入 ExtendsBound。NONE 和已经是 ExtendsBound 的来源保持自身。`uninherited` 解一层。`NullabilitySource.multiSource` 展开多来源并去除 NONE，空集合回到 NONE，单项直接用。全为 ExtendsBound 时先合并内部来源再整体继承。
* `join` 在值不同时优先 NULLABLE，其次 UNKNOWN，再次 NOT_NULL。`meet` 先取 NOT_NULL，其次 UNKNOWN，再次 NULLABLE。值一样时两者均保持相同来源或合并不同来源。`intersect` 对空集合返回 UNKNOWN，单项保留，多项按值分组，100、132、164 依次采用首个存在的 NOT_NULL、UNKNOWN、NULLABLE 组，只合并获选组的来源。
* `instantiatedWith` 的接收方为使用处。值相同时，来源为继承或 NONE 则选传入项，否则保留使用处。不同值时使用处 NOT_NULL 优先。使用处是继承来的 NULLABLE，或传入 NOT_NULL 且使用处来源为继承，均取传入项。使用处为未知而传入为非继承的 NULLABLE 时也取传入项。余下仅在使用处来源 NONE 时用传入项。
* `ofTypeParameter` 先对所有 super types 空性求 intersect 再继承。结果等于 UNKNOWN 时，经 manager 在 67 查自身注解，再查默认 TYPE_USE，找到后均标为继承。`toNullabilityAnnotationInfo` 解一层继承，若为多来源只取迭代首项。显式注解记是否来自上界，容器注解带 container 标志，其他返回 null。

## Rust 对照

`crates/java/src/resolve/types/inference.rs::member_params` 取原 class_params，对变型实参用原 base 求 upper_bound，super 增加第二个参数作下界，再把 Identity::Capture 写入克隆映射。这里要继续区分声明实参、完整捕获替换器和按上下文判等的引用身份。类型注解的识别与默认值还要追 `JavaTypeNullabilityUtil`、`NullableNotNullManagerImpl` 和实际注解提供者。
