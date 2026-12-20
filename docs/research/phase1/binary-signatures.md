# class 签名与注解如何落到类型

IU-263.8311.190。接[二进制成员](binary-stubs.md)和[参数](binary-parameters.md)。核对平台打包的 ASM、`SignatureParsing`、`FirstPassData`、`StubBuildingVisitor` 与注解容器。以下编号为对应方法字节码偏移。类文件的属性顺序、ASM 触发访问器的顺序、最后安装到声明或类型的顺序需要分开。

## 访问器调用次序

`ClassReader.accept` 在 681 访问类头，705 源文件，723 模块，734 nest host，819 外部类，867、928 可见和不可见声明注解，1009、1090 两种类型注解，随后自定义属性、nest 成员、允许的子类。1292 处理内部类，1331 组件，1364 字段，1397 方法，1406 结束类。内部类递归发生在父类的字段和方法回调之前。并非所有回调都会生成 stub，也不能直接把回调次序当作后续 PSI 遍历次序。

`readMethod` 在 528 取得方法访问器，660 读参数名，676 读注解默认值，749 和 811 读方法声明注解，890 和 969 读类型注解，997 和 1012 读参数声明注解，再读其他属性和局部变量，1089 结束。`readField` 334 取访问器，393、455 声明注解，534、613 类型注解，651 其他属性，663 结束。可见和不可见分别传布尔值，下述 stub 访问器均未仅凭这个值排除不可见注解。

## 先留住 JVM 的类型结构

* `SignatureParsing.CharIterator` 以 U+FFFF 表示结束，next 到尾后不再推进。`parseTypeParametersDeclaration` 没有左尖括号时返回 EMPTY。每个类型参数从当前位读到冒号，提前到尾抛 `ClsFormatException`。`parseTypeParameter` 在 55 经名称映射取文本，89 对每个冒号后的上界只尝试 L 类和 T 类型变量。**第一个空上界也在 116 进入数组**，其余空上界略过。`getBoundType` 先按形参序号再按原始上界序号查，越界无目标。`createTypeParameter` 才从 extends 列表去掉首个空项。若提前删掉该项，接口上界注解会落错位置。
* `parseTypeVariableRefSignature` 从 T 后读至分号、右尖括号或结尾。分号消耗，右尖括号留给外层，结尾报错。`parseParameterizedClassRefSignatureToTypeInfo` 从 L 或递归进入时的点号之后读 JVM 名，遇空格会去掉名字中的普通空格。73、147 是两条去空格的路径，81、155 经第一遍的内部名映射。尖括号内至少读一个成分，201 关联实参。之后只接受分号或点号。递归内类必须为引用类型，304 用 `withOuter` 从最外层连接，保留每一层自己的类型实参。
* `parseVariance` 识别星号、加、减，还会消耗点号或等号并按无变型处理。星号直接产生通配符，其他项先读数组维度，再读基本类型、void、L 或 T。逐层包装数组，最后才包装 extends 或 super。未知记号返回空，要求类型的调用方转为格式异常。`parseTypeStringToTypeInfo` 本身不额外检查是否耗尽整串。类签名继续读剩余接口，方法签名另读异常，失败分流见[成员解析](binary-stubs.md)。`withEllipsis` 对数组改成省略号，已经是省略号时复用，其余种类抛不支持异常。

## 注解属于哪个对象

| 访问器 | 落点和例外 |
|---|---|
| 类、方法、字段、组件、参数的声明注解 | `isSupportedAnnotationDescriptor` 接受空或不含加减号的描述符。对应 `PsiAnnotationStubImpl` 追加到修饰符。package-info 的修饰符归属包。参数先按声明属性独立处理忽略数 |
| 类类型注解 | 0x00 类型参数，0x11 原始上界，0x10 的 -1 为父类，其余有效序号为接口。没有可用 TypeInfo 时返回空 |
| 方法类型注解 | 27 返回类型，49 和 71 直接按可见参数下标取类型，97 方法类型参数，124 上界，144 取异常下标。接收者没有对应分支。目标空在 191 返回，232 调收集器 |
| 字段与组件类型注解 | 各自预建一个以字段或组件 TypeInfo 为根的收集器，直接传入路径和描述符。结束时安装 |
| 注解方法默认值 | `visitAnnotationDefault` 不写注解名，将累积的值文本交给方法 stub 的 `setDefaultValueText` |

`AnnotationTextCollector` 有描述符时先写注解名，首次有参数才加圆括号，后继用逗号分隔，有名字才写等号。普通值走 `constToString` 的注解模式。枚举值写类型和成员，嵌套注解递归，数组使用无描述符的子收集器并包大括号。结束时才回调。类型注解的 `ClsTypeAnnotationCollector.collect` 直接创建收集器，没有复用声明层的加减号过滤。

## 从外向内的路径怎样变成从内向外

`ClsTypeAnnotationCollector.translatePath` 在 10 计算初始深度。`TypeInfo.RefTypeInfo.innerDepth` 有外层且 `FirstPassData.isKnownStatic(jvmName)` 不为真才递归加一。静态嵌套会切断外层。无 ASM 路径时返回长度等于深度的全 1 数组，深度为零时返回空路径。

1. 68 取路径步骤。INNER_TYPE 使剩余深度减一，已经为零则失败。遇到其他步骤，先按剩余深度写 1 并在 118 沿 outerType 退向外层，需要引用类型。
2. ARRAY_ELEMENT 要求数组或省略号，189 取子类型，196 写 0。WILDCARD_BOUND 要求 extends 或 super，235 取子类型，242 写 2。TYPE_ARGUMENT 要求引用，251 取参数序号，271 取该层实参，278、285 写 3 和序号。未支持的步骤、类型不匹配、实参不存在时放弃这条路径。
3. 304 按子类型重新计算深度，结束后在 324 补齐余下的 1。转换失败时不增加注解条目。成功时按收集次序存路径和文本。类、方法按目标 TypeInfo 分组，`visitEnd` 先安装注解再填类型参数列表。`TypeInfo.setTypeAnnotations` 忽略 NULL 哨兵，其他对象重复设置抛错。

`ExplicitTypeAnnotationContainer` 对数组、外部类、上界各剥掉匹配的第一个字节，类型实参要同时匹配 3 和序号并剥掉两个字节。没有匹配用 EMPTY。写入时依次存 short 项数、每项的 short 路径长度、路径与 UTF 文本。读取项数为零也返回 EMPTY。`createAnnotationStubs`、`appendImmediateText` 和惰性 provider 只消费空路径。编译元素构造 `ClsTypeAnnotationImpl`，其他元素用 Java 工厂从文本重建，`withOwner` 产生另一个 provider。

## Rivo 对照

`76d1a4b` 的 `crates/java-se/src/generics/parse.rs` 要求完整签名并有深度、长度、槽数、总节点等限制。`parameters` 没有为缺失类上界保留空项，`ty` 在类名上直接把美元号换成点。`crates/classpath/src/classfile/annotations/targets.rs` 对枚举或带外层实例的构造器跳过参数表和形参类型目标，其他参数表也须与可见长度完全相同。其 `type_path` 消耗但跳过类型参数、父类、上界、接收者和异常目标。`contracts.rs` 的路径判断只接受全零路径，`visits.rs` 则跳过类型用法。普通方法、内部类构造器、泛型上界和嵌套类型的可空性输入需按消费者分别核对。并未将静态差异直接计为四个工具的响应差异。
