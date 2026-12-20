# BaseInspectionVisitor 如何生成问题

IU-263.8311.190。衔接[具体访问器](gadgets-visitors.md)与[描述符](local-descriptor.md)。BaseInspection 的实例短名首次读时从类简单名去后缀并缓存，若没去掉任何后缀则在该默认实现抛 AssertionError。包装器仍按自己的 EP 规则取短名。BaseInspectionVisitor 初始 inspection、holder 为空，onTheFly 为 false，成功创建后由工厂写入。getCurrentFile 用 holder.getFile()。

PsiReferenceExpressionImpl.accept 在 JavaElementVisitor 上调 visitReferenceExpression。JavaElementVisitor 的该默认方法为空，BaseInspectionVisitor 明确改走 visitExpression。因此只覆写通用表达式方法的检查也可能见到引用。子类是否再委托 super 需要单独核对。

## 登记哪一段

| 调用后缀 | 传给 registerError 的元素 |
|---|---|
| NewExpressionError | 优先 getClassOrAnonymousClassReference，缺失且类型为 PsiArrayType 才从首子项后找下一个 PsiKeyword。找不到不报。 |
| MethodCallError | methodExpression.getReferenceNameElement，非空才报。 |
| StatementError | 首个直接子项，非空且文本长度非零才报。 |
| ModuleError、FieldError | 直接传 nameIdentifier。 |
| MethodError、VariableError、TypeParameterError | 先确认 nameIdentifier 非空。 |
| ClassError | 枚举常量初始化器取所属常量名，匿名类取 baseClassReference，其他取类名标识符。目标为空跳过，非物理目标改用 navigationElement。 |
| ModifierError | 取 modifierList 的直接子项，文本和目标修饰符精确相等就登记。91 调用后 97 跳回 53，继续检查后面的子项。 |
| ClassInitializerError | 使用主体左花括号，缺失改用整个 initializer。 |

普通 registerError 缺省 GENERIC_ERROR_OR_WARNING。带类型重载在断言开启时要求非零长或 PsiFile。41 先准备修复，51 动态调用 inspection.buildErrorString，66 调 ProblemsHolder.registerProblem。registerErrorAtOffset 对应 12、23、36、54，范围由 offset 和 offset + length 构成。registerErrorAtRange 仅当起点长度为零且起止是同一对象时跳过。其余在 35、45 生成修复与消息，70 用 manager、两端元素、通用类型和 onTheFly 构造描述符，81 登记。registerPossibleProblem 对 null 直接跳过，其他交 holder，不经过上述消息生成。

## 修复、可见性和消息

* createFixes 先看 onTheFly。非即时检查且 11 的 buildQuickFixesOnlyForOnTheFlyErrors 为真，直接返回空数组。否则 35 先调 buildFixes，非空直接用。只有数组长度为零时才在 60 调 buildFix，结果为 null 返回空数组，否则建单元素数组。基类实现依次给 false、空数组和 null。createAndInitFixes 按顺序只给 InspectionGadgetsFix 设置 onTheFly，随后才生成描述。
* isVisibleHighlight 在非即时直接 true。即时则对 inspection.getShortName 和当前元素调用 InspectionProjectProfileManager.isInformationLevel，返回其反值。后者先找显示键，缺键给 false，有键则取项目当前方案和元素级别，与 DO_NOT_SHOW 比较。此判断是访问器可调用的帮助方法，registerError 本身没有统一加此门槛。
* 最终调用进入 [ProblemsHolder、范围、修复与指针](local-descriptor.md)，之后还有[消息模板](local-message.md)及[高亮转换](local-highlight.md)。不能从表格中的 register 调用次数直接推断输出数。

Rust `crates/inspect` 中的位置映射要区分声明名、匿名基类、导航元素、语句首子项、相对范围和跨元素描述符。这里只核实共用登记分支，具体工具的消息参数、修复对状态的影响仍需逐个查。
