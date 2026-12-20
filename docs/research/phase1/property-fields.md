# 访问器对应的字段从哪里来

IU-263.8311.190。同一个 `PropertyUtil` 同时影响文档与检查。

* `JavaDocInfoGenerator.generateMethodJavaDoc` 优先取预处理后的方法说明。缺说明且非 rendered 时先找可继承的说明。找不到继承上下文才在 349 查 getter，未得字段再在 360 查 setter。字段注释预处理后仍有说明时打印来源标题、字段链接、换行和说明内容，内容使用空的继承提供器。已经找到继承上下文但缺 provider 不会进入字段后备。
* `SideEffectChecker$SideEffectsVisitor.getMethodSideEffect` 在 17 查 getter，直接用该字段是否 volatile 得到副作用结论。在其他检查都走过后，99 还可能靠 setter 判定写入。两个入口都没有把字段名从方法前缀直接推出来。

## PropertyUtil 分流

`getFieldOfGetter` 默认使用索引。`getFieldImpl` 17 排除有参数的方法。LightRecordMethod 从对应 record 分量取字段。其余在 62 经 `PsiUtil.preferCompiledElement` 映射到 ClsMethodImpl 时 91 查编译访问器。原方法是 physical 的 PsiMethodImpl 时 112 查源码 gist。若以上条件都没选中，125 用调用方提供的返回表达式查字段。索引分支返回 null 不会再落入显式方法体判断。

`getFieldOfSetter` 只接受恰一个参数。37、46 优先处理 physical 的 PsiMethodImpl，原方法是 ClsMethodImpl 时 74 查编译访问器。82 为其余显式方法体分支。两条索引分流顺序并不相同。

结果还需通过 `checkFieldLocation`。12 以方法为位置判字段可访问，static 方法要求 static 字段，57 要求方法所属类为字段所属类本身或其深层子类。getter 还要有返回类型且与字段类型 equals，setter 需要字段类型与唯一形参类型 equals。

### physical 源码

`JavaSimplePropertyGistKt` 延迟创建 [PsiFileGist](file-gists.md)，id 为 `java.simple.property`，版本 3。`findSimplePropertyCandidates$1.visitNode` 在 7 把没有存根的代码块剪掉。每个 METHOD 在 28 调 `extractProperty`，非空才在 56 存入，77 无条件增加方法序号。`SimplePropertiesExternalizer` 保存条目数，再逐项写整数序号、EnumeratorStringDescriptor 序列化的引用文本、是否 getter 的布尔位。

1. 初始按构造器处理。遇 TYPE 要求恰一个子节点，记是否 void 后标为普通方法。在此之前遇方法名 IDENTIFIER 直接拒绝。形参表里没有 PARAMETER 且非 void 按 getter。其他只接受一个有名字的参数，按 setter。此处没有 get、is 或 set 的名字前缀要求。
2. 253 处理 getter，块中按语句类别过滤后恰一条，须为 return。173 取允许的表达式，198 递归检查首个表达式限定链，只允许引用、this、super 和括号。239 取文本。273 处理 setter，也要求唯一语句，须为含简单等号赋值的表达式语句。两个操作数，右侧去括号后的文本等于参数名且左侧原文本不等于参数名才保存左侧文本。两者取文本传入的 skipTypes 为空引用。
3. `resolveFieldFromIndexValue` 限 JavaFileType。25 经 `JavaStubImplUtil.getMethodStubIndex` 扫文件 StubbedSpine，只计 METHOD，以 PSI 对象相同为准，-1 退出。38 读该序号，72 检查方向，缺项或相反方向都无结果。122 用所属类为上下文把存储的文本重新解析成表达式。137 走 `getSimplyReturnedField`。
4. `PropertyUtilBase.getSimplyReturnedField` 去括号后须是引用。其限定部分去括号后，允许为空、PsiQualifiedExpression 或能解析到类的引用。再解析整个引用，只接受字段。索引中记录的字符串本身还不能证明绑定到字段。

### 编译声明与其他 PSI

`ProjectBytecodeAnalysis.findFieldForAccessor` 对零参数取 Direction.Out，否则取 In(0,true)。成员键不存在给 null。经 EquationProvider 适配后依次查对应方向，第一个 FieldAccess 取其字段名，在访问器包含类上 `findFieldByName(name,false)` 后立即返回，不搜索父类。方程生产和成员键需与字节码推断一起核对。

显式 getter 后备经 `getGetterReturnExpression` 要求非构造器、零形参且命名通过，get 对应非 void，is 默认只接受 boolean。`checkPrefix` 要前缀后还有字符，首字符不能为小写，或至少两个字符且第二个不是小写。方法体必须唯一 return，再作上述引用解析。显式 setter 只检查 startsWith(set)，方法体唯一语句为简单等号赋值，去括号的左侧须为允许限定的字段引用，去括号右侧必须是无限定且能解析到参数的引用。

Rivo 对照 `crates/java/src/navigation/java_doc/comment.rs` 的 `getter_or_setter_field_doc`、`crates/inspect/src/calls/contracts.rs` 的 `accessor`、`crates/inspect/src/unused/usage.rs` 的 `accessor_property_name`。现有文档代码在声明语法树上找单条语句和字段名。调用者区分字段文档、volatile 副作用和命名，不能用单一名称判断代替定位、类型及可见性。
