# ResourceInspection 何时放弃报告

IU-263.8311.190。[八个专用检查](resource-creation.md)共用如下判断。[AutoCloseableResource](auto-closeable.md)复用变量绑定和逃逸，另行组合条件。初始 insideTryAllowed 为 false，anyMethodMayClose 与 ignoreResourcesWithClose 为 true。ResourceInspection 写设置时排除后两个字段再按各自默认 true 写差异。

## 取绑定变量

getVariable 先用 getParent。ParenthesesUtils.getParentSkipParentheses 向上同时跳过圆括号和类型转换。缺父或原表达式无类型返回 null。若父为引用且祖父是方法调用，每轮在 54、59 要求原类型和该调用的类型 equals，相等才继续越过该调用，不等立即返回 null。

* 赋值取左侧引用 resolve 为 PsiVariable 的目标，父本身是 PsiVariable 直接用。条件表达式递归向外再取。
* 若父是表达式语句，且位于箭头规则主体内、规则的直接父为代码块、再上层是 switch 表达式，递归取 switch 的绑定。yield 经 findEnclosingExpression 找到 switch 时也递归。其他形状不能由这段建立绑定。

## 专用检查的安全关闭

1. isSafelyClosed 要有变量和创建位置的外层语句。25 先取下一个同级语句。允许在 try 内创建时，向父级找最近的 try，在 95 检查 finally。无须先证明创建点位于 try 的哪个子块。
2. 103–128 仅在首次同级查找跳过不显著语句。isSignificant 用递归行走访问器发现任一表达式就 stopWalking 并返回显著。若已无下一个，131–186 向外层语句移动，若其直接父为 if 就把 if 整体当成当前语句，再查下一个同级语句。向外循环**没有跳回 103**。找不到父语句为 false。
3. 下一个是 try，219 先看 finally，再查语句关闭。其他在 211 直接查语句。isResourceClosedInFinally 要求同时有 tryBlock 和 finallyBlock，实际只让 CloseVisitor 遍历 finally。命中后不再向下行走。直接调用时匹配当前检查的 isResourceClose，另一路允许引用全文等于变量名、是表达式列表的唯一实参、父调用名区分大小写含有 close，且 resolve 与变量相等。
4. 语句关闭对表达式语句只认方法调用。MethodCallUtils.isMethodCallOnVariable 先比名字，再剥去限定符圆括号，必须是解析到该变量的引用。默认名 close，RecordStoreResource 用 closeRecordStore。对 try 只递归其 try 块首条直接语句。对普通块同样只看首条。
5. 对 if 只接收二元不等比较且右侧存在。左侧类型为 null 类型，要求右侧引用解析到变量，右侧为 null 类型时反向验证。若**两侧都不是 null 类型**，246 仍跳到 291，293 继续检查 then 分支。没有遍历 else。这个判断不能简化成必须是与 null 比较。

## 两层逃逸

isResourceEscaping 先排除绑定到字段的创建。19 判断限定符引用是否解析到 java.lang.System 的 out 或 err 字段。29 若当前调用中任一实参可以接管所有权，或方法调用的限定符本身也是资源创建，也返回 true。默认 canTakeOwnership 复用各自 isResourceCreation。

38 从 ExpressionUtils.getPassThroughParent 看外部上下文，连续穿过括号、转换、条件表达式的非条件部分、箭头规则的 switch 表达式和 yield 的外围表达式。lambda 返回类型与 void 不相等时成立，含未知返回类型。return 成立。赋值只剥右侧圆括号，与原创建表达式不同一对象时 112 直接成立，写向字段也成立。实参列表向上穿过匿名类后若为调用，直接返回 anyMethodMayClose 或外层也是资源创建的结果。

其他情况要求有绑定变量，并从变量位置向上找 PsiCodeBlock，遇 PsiMember 停。230、239 建 EscapeVisitor 扫整个代码块，未截成创建点之后的后缀。跳过 lambda 和类体，标志置位后不再下行。

* return 去括号和转换后若是指向变量的引用即逃逸。赋值同样检查右侧，且左侧去括号和转换后必须是指向字段的引用。
* ignoreResourcesWithClose 开启时，引用路径要求 ExpressionUtils.isReferenceTo 命中变量、外层调用名为 close 且不在创建循环外。方法调用路径在 45、54 只检查名字忽略大小写包含 close 或 cleanup，62 检查循环，70 置标志，**这一路未比较接收者或参数与绑定变量**。创建点无外层循环即不限制，否则要求调用位于创建点最近循环内。
* anyMethodMayClose 为真时，逐个实参去括号、转换，必须是同一变量的引用。若为方法调用，110 查[契约指回的表达式](contract-return-place.md)，124 以对象身份比较，同一对象 127 从该回调返回，否则 130 标逃逸。该 return 不会终止外部的 visitMethodCallExpression。
* try 资源变量的初始化式或已有变量资源表达式指向绑定变量也成立。ExpressionUtils.isReferenceTo 跳过圆括号，拒绝带限定符的局部变量与参数引用，其余走引用的 isReferenceTo。

这些是 PSI 上的语句、对象身份和遍历条件。`crates/inspect` 的诊断产生逻辑需完整保留早退先后及其各自适用的检查。
