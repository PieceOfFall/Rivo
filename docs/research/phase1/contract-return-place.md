# 哪个 PSI 表达式代表契约的返回值

IU-263.8311.190。从[资源逃逸](resource-escape.md)和 [AutoCloseableResource](auto-closeable.md)回查 JavaMethodContractUtil、ContractValue、ContractReturnValue、ExpressionUtils、MethodCallUtils 和 MethodCallInstruction。其他需要判断调用是否原样返回参数的检查也能用这条链。

## 按顺序选择契约

findReturnedValue 对空调用返回 null，否则取[方法调用契约](method-contracts.md)，用 getNonFailingReturnValue 找结果，再用该对象的 findPlace(call)。不能直接扫描列表中第一个返回参数的项。

* 4 建空的失败条件列表。按原顺序遍历。42 若当前条件为空，或 58 当前每个条件都能在之前保存的失败条件中找到一个与它互斥者，则 65 直接返回当前契约的返回值。这里在 73 判断 isFail **之前**。
* 未满足上述条件且返回值为 fail，只有恰好一个条件才在 102 加入失败条件列表，多条件 fail 也继续。未满足且返回值非 fail，76 跳到 111 退出，返回 null。耗尽同样为 null。
* isExclusive 基类为 false。独立布尔常量只与相反的布尔常量对象互斥。Condition 对另一个 Condition，左右各自相等且关系互为否定即真。左右对调时要求另一关系的否定等于当前关系翻转。关系相同则还可由另一左值等于当前左值且两右值互斥，或另一左值等于当前右值且另一右值与当前左值互斥来成立。其余 false。

## 返回位置

* ContractReturnValue 默认 findPlace 为 null。this 对方法调用返回 ExpressionUtils.getEffectiveQualifier(methodExpression)，有显式限定符直接返回同一对象。无则解析成员，解析失败或静态环境非法引用实例成员为 null。静态成员有名且非隐式的所属类可构造类引用。实例成员沿当前类和外层类查继承或自身等价，遇静态边界退出。外层隐式类不能构造限定 this，普通外层需要限定名或局部类名。可构造时生成相应 `Outer.this`，普通情形才由工厂生成 `this`。合成 PSI 与原始 null 限定符不会对象相等。
* ParameterReturnValue 按零基序号查实参。无列表、下标越界均返回 null。若目标是最后一个实参且 MethodCallUtils.isVarArgCall 为真也返回 null。否则返回原始 args[number]，此处没有剥括号或转换。
* MethodCallUtils 用 resolveMethodGenerics，只有解析到可变参数方法且有实参表才调 MethodCallInstruction.isVarArgCall。设实参数 a、形参数 p。a 大于 p 或 a 等于 p 减一时为真。a 等于 p 且 p 正时，仅在最后实参类型已知、代换后的最后形参类型不能接受它时为真。其余为假。
* AutoCloseableResourceVisitor.isReturnedByContract 在 30、35 先要求返回位置非空且与**原始** qualifier 相同，否则 42 在原始 args 用 ArrayUtil.indexOfIdentity。EscapeVisitor.visitCallExpression 比较的却是跳过圆括号和类型转换之后的引用。二者接受不同对象。

对照 `crates/inspect` 时，返回某个形参的事实还要保留调用点、实参对象、返回顺序、失败条件和可变参数调用形态，不能只保留返回类型。
