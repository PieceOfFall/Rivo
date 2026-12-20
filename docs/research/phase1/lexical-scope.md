# 从代码块到字段冲突

IU-263.8311.190。沿[引用分派](reference-resolution.md)中没有限定符的 `treeWalkUp` 查 Java PSI 代码。这里的 true 表示可继续遍历，false 表示要求调用者停止。处理器另有结果容器，单看返回布尔值无法得知是否解析成功。下列偏移在各自的方法内部。

## 为什么名字集合不能充当声明表

`PsiCodeBlockImpl.processDeclarations` 先发 `SET_DECLARATION_HOLDER`。若从块外进入（`lastParent == null`）立即返回 true。否则 `buildMaps` 使用 `PatternResolveState.WHEN_BOTH`（68）和 `PsiScopesUtil.walkChildrenScopes`（79），从块末端扫可提供的声明。局部变量与模式变量共用一个集合，类用另一个集合。在各自集合内重名时标冲突、清空两集合并停止预扫。变量和类之间同名本身不会触发这一步。

三个 volatile 字段存放类集合、变量集合和冲突位，写入点分别在 104、128、145。`clearCaches` 将两个集合置空、冲突复位。冲突时 `buildMaps` 返回 null。未冲突且有 `NameHint` 时按 `ElementClassHint` 过滤需要的类别，只要相应集合可能有目标名，就在 181 或 221 调 `walkChildren`。名字不可能出现则直接返回 true。冲突或没有提示时在 234 无条件回到遍历。

`PsiScopesUtil.walkChildrenScopes` 从块内直系 `lastParent` 的前一个兄弟开始。该兄弟为空则本层结束。无直系边界时从末尾开始。逆行中每个节点都收到原始 `place` 和空的子级 `lastParent`，遇 false 立即停止。`PsiCodeBlockImpl.walkChildren` 对 switch 块单独复制这段循环，在遇到每个 `PsiSwitchLabelStatementBase` 时先于 104 将模式状态改成 `WHEN_NONE`，然后在 119 调该节点的声明处理。

## 声明自己的可见区

| 代码 | 跨边界传递的条件 |
|---|---|
| `PsiDeclarationStatementImpl.processDeclarations` | 发声明持有者事件，按 `getDeclaredElements()` 的顺序处理。元素恰好为 `lastParent` 时，只有类且类别提示接受类才执行。其他元素中匿名变量须有 `PROCESS_UNNAMED_VARIABLES == true`。这里的相等分支结束后仍可继续本列表，不是按名字命中即截断列表。 |
| `PsiLocalVariableImpl.processDeclarations` | `lastParent` 为空就放行。上下文为 `JavaDummyHolder` 时直接执行本变量。否则只有直系子节点且角色为 `ChildRole.INITIALIZER`（21）时执行。声明语句跳过当前变量和初始化式能看到该声明分属两处逻辑。 |
| `PsiMethodImpl` → `PsiImplUtil.processDeclarationsInMethod` | `DummyHolder` 先换首子，只有代码块来路算方法体。传方法类型参数列表。 |
| `PsiImplUtil.processDeclarationsInLambda` | 普通来路必须与 lambda 体是同一对象。虚拟节点首子可以是表达式或代码块。不传类型参数列表。 |
| `processDeclarationsInMethodLike` | 41 发声明持有者事件。需要类且有类型参数列表时先在 89 处理全部类型形参。`PsiTypeParameterListImpl` 逐项执行到遇 false。只有从体内来才遍历值参数，145、178 间检查匿名参数开关，再执行。 |

## 处理器在什么时候停

`VariableResolverProcessor` 使用 `ElementClassFilter.VARIABLE`，声明种类允许变量、字段、枚举常量。表达式限定符先由 `PsiUtil.getAccessObjectClass` 求访问类。目标是类型参数时，建立参数类型并应用已有替换，所得数组按文件语言级别转数组类，类类型取解析结果。目标直接是类时保留该类。

* `FilterScopeProcessor.execute` 让过滤器结合当前声明持有者判断。通过后若有下游就交给下游，否则取 `ResolveState` 的替换交给 `add`。注意派生的 `ConflictFilterProcessor.handleEvent` 自己处理层次事件，不能推定所有事件都转交给基类。
* `ConflictFilterProcessor` 在有名字且收到 `CHANGE_LEVEL` 时于 24 调 `getResult`。后者直接把原列表交给冲突处理器（51）。若处理器返回候选则清表（64）只留该候选。若返回 null，保留它已做的删除。最后缓存数组，每次添加新候选都清缓存。
* 下一次 `execute` 首先在 36 检查唯一的缓存结果是否允许停止，然后才在 60 检查名字。默认可访问就停。变量处理器在带可见性检查器的 Java 代码片段中遇到成员，还要用该成员、访问类、当前文件解析来源和空文件参数再调 `JavaResolveUtil.isAccessible`。
* 字段或名字不符时采用上述返回值。其他元素经 `VariableResolverProcessor.execute` 在 50 调父类后，58 按结果列表是否仍为空继续。这使同名局部命中可以在本层内直接停止。

`JavaScopeProcessorEvent.isEnteringStaticScope` 接受显式 `START_STATIC`，也接受退出有 static 修饰符的作用域。`VariableResolverProcessor.handleEvent` 在 16 判断进入，若附带的是声明语句中的局部类，设为 `STATIC_NO_CONSTANTS`，一旦进入就不会退回普通 `STATIC`。`SET_CURRENT_FILE_CONTEXT` 另存文件上下文。构造 `CandidateInfo` 时保留元素、替换、访问位置、访问类、静态错误位和该上下文。非静态域或元素本身为 static 时无错误。其他字段一律标错。其他变量只有普通 `STATIC` 且 `PsiUtil.isCompileTimeConstant`（65）才豁免。静态错误位本身没有删除候选。

## 多候选如何消歧

`JavaVariableConflictResolver.resolveConflict` 用数组快照遍历，删除发生在原列表。零项返回 null，单项直接返回。首项非字段时直接返回首项。首项为字段时把它作为当前项，逐一比较。记当前类为 O，新字段类为 N，当前候选的 `getCurrentFileResolveScope` 为 S。`S.isInheritorDeep(A, B)` 在查向 A 的继承路径时排除 B。

1. 新项非字段时，若为 JVM 局部变量，或当前字段不可访问，直接返回新项。其余情况删除新项（127）。
2. 两类存在且 N 继承 O（185）时，只有 S 是类，并且 S 等于两者之一或排除 N 后不再继承 O（234），才删除当前项并换成新项（245）。若前一个继承判断为假，270 反查 O 是否继承 N。此时 S 不是类也满足遮蔽条件，S 为类则按相反方向检查旁路（328）。成立就删新项（339）。
3. 仍未决定时先查新项可访问性（350），不可访问则删新项。再查当前项（370），不可访问则换新项。同一元素对象（403）只留一份。
4. 两个可访问的不同字段还要检查 O 是否继承 N。若不继承，或 S 是非匿名类且排除 N 后依旧继承 O（489），在 510 返回 null，保留尚存歧义。其余删新项。遍历结束在 519 返回当前项。匿名类例外只在这一判断。

## Rust 对照位置

基线 `76d1a4b` 的 `crates/java/src/resolve/lookup.rs::local_definition` 先在相同 owner 内按名称、声明偏移和 `local_visible` 逆找局部，随后找第一个同名参数。`resolve/mod.rs::local` 再区分参数、var 或缺省类型和普通声明，构造绑定。字段另有 `resolve/api/fields.rs` 的字段视图和导入处理。对照时要分别核对词法可见区、模式状态、静态错误、访问类、文件上下文和旁路继承。仅比较最后一个名字不能证明这几步相同。

本页只覆盖声明边界、变量处理器与字段冲突。各语句提供模式变量的条件、类层产生同名字段的过程、`isAccessible` 内部和常量判定需要继续按代码区分。
