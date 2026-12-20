# 调用怎样找到要遍历的声明

IU-263.8311.190。接 [两类引用分派](reference-resolution.md) 和 [词法查找](lexical-scope.md)。指令位置来自 `PsiScopesUtil`、`PsiNewExpressionImpl`、`PsiResolveHelperImpl` 等类的同版字节码。

## 调用方先决定候选用途

| 入口 | 请求与输出 |
|---|---|
| `PsiMethodCallExpressionImpl.resolveMethod` 和 `resolveMethodGenerics` | 分别问 methodExpression.resolve 与 advancedResolve(false)。引用解析的 `resolveToMethod` 创建 MethodResolverProcessor，调用 `setupAndRunProcessor(...,true)`。设置失败异常转空。处理器用实参列表、空的预计算实参类型、文件语言级别和文件创建 JavaMethodsConflictResolver |
| `PsiResolveHelperImpl.getReferencedMethodCandidates` | 用 MethodCandidatesProcessor 和 DuplicateConflictResolver，显式传入是否补默认构造器、是否接受变长形式。双参数版本的后者固定 false。也捕获 MethodProcessorSetupFailedException 并交空候选 |
| `PsiResolveHelperImpl.hasOverloads` | 处理器无冲突消解器，允许变长。普通调用设非构造和引用名，new 取类或匿名基类引用、设构造和引用名，分别直接走 resolveAndWalk。最终只看候选长度是否大于 1。此值并非唯一声明数 |
| `PsiNewExpressionImpl.resolveMethod` | 走 resolveConstructor → resolveMethodGenerics → multiResolve(false)，恰一个才保留 JavaResolveResult，否则 EMPTY。与只列可选构造器的入口分开 |

## setupAndRunProcessor

方法调用先在 45、50 放入表达式实参列表和显式类型实参，仅非空的类型实参数组更新处理器。有限定且名字不是关键字才走限定路径。无此条件时缺名字直接返回。

* 普通标识符在 550–573 清构造标志、按名字节点文本设名、清 accessClass，以引用执行 `resolveAndWalk`。
* `this(...)` 要求上下文类，缺失抛设置异常。在 143–160 进入构造模式，以该类为 accessClass，用初始 ResolveState、空 lastParent、调用为 place 处理类声明。允许补默认构造时再到 173。
* `super(...)` 同样要求上下文类。直接父类型解析不到类就没有候选。从当前类和直接父开始，284 取 `getSuperClassSubstitutor(runSuper,aClass,EMPTY)`。当前类为 static 则停止，否则移到外层上下文类和它的父类继续，缺父的那层不加映射。375 按收集逆序 putAll。390、395 设构造模式并清 accessClass。400 枚举直接父类构造器，451 带上述替换逐项 execute，遇 false 立即退出，走完才可能在 471 补默认构造。
* `new` 在该通用枚举路径 1061 取类或匿名类的基类引用。缺失或 1087 的 advancedResolve(false) 没有类均抛设置异常。1124–1169 设构造、以解析类为 accessClass、填参数和类型实参，携带类解析替换调用类的 processDeclarations，lastParent 为空，place 为 new。1182 依开关补默认构造。

### 限定方法调用

缺名字抛设置异常。只在名字为标识符且限定符是表达式时继续。取表达式类型后按顺序处理。

1. 类型已知且限定引用解析为枚举常量，有 initializing class 时 780 调 `getOverridingMethod`。仅查本类同名方法，要求有基类、至少一项在基类上找得到父方法，且全部同名方法对应的父方法都为 public、返回类型被 Comparing.equal 判等。任意一对协变返回不等或父方法非 public 都取消整个优先分支。满足时 800 用初始化类和空替换进入 processQualifierResult，随后返回。
2. 类型为 null 时限定符必须也是 Java 代码引用，否则抛设置异常。824 执行 advancedResolve(false)，只有目标为类才在 845 发 START_STATIC，856 用其结果处理声明。目标为其他种类不补方法候选。
3. 析取类型先取最小上界。捕获通配符 915 先按使用处 resolveScope 反复校正 upper bound，直到脱离捕获。数组上界原样保留，其他非空上界经 `InferenceSession.createTypeParameterTypeWithUpperBound`，缺失则无结果。
4. `processQualifierType` 先 ensureValidType。类类型用 resolveGenerics，数组按组件和调用处语言级别生成数组类类型再 resolveGenerics。交集按 conjunct 顺序递归，任一 false 停止。没有相应类型分支则返回 true，不凭空造方法。
5. `processQualifierResult` 缺解析元素抛设置异常。类型形参在 61 自身作 accessClass。普通类且非 super 表达式，98、109 经 `PsiUtil.getAccessObjectClass` 设访问类。super 只有还有限定、语言至少 8、目标为 `java.lang.Cloneable` 接口时 171 设置。接着设非构造、取调用方法名、写入限定符结果的替换，217 调声明处理，lastParent 与 place 均为调用。

## new 的直接解析与轻量构造器

`getConstructorFakeReference` 在 new 表达式上缓存多值引用，依赖 PsiModificationTracker.MODIFICATION_COUNT。`resolveInner` 有 classRef 时，只接受向后跳过空白注释紧跟的表达式列表，工厂从类引用建类型，place 是 new。无 classRef 才找匿名类节点，取基类类型及内部参数列表，place 是匿名类。两者都进 `multiResolveConstructor`，缺相应结构给空。引用本身没有元素内范围，不能直接当作导航锚点。

`PsiResolveHelperImpl.multiResolveConstructor` 先解析类型泛型，类为空交空表。59 保存原替换。若实参表父为匿名类，处理器的 accessClass 是匿名类，115 另解析基类决定枚举对象，失败交空。其他情况下 accessClass 是 null。构造处理器向上跳过匿名类取 PsiCallExpression 的类型实参。174 查构造器，213 逐项 execute，false 停止。零个时 236 建默认构造器，252 **带原替换走 execute**，258 再取消解结果。单数 `resolveConstructor` 只接收一个结果。

`LightDefaultConstructor.create` 在 4 先查类上 user data。未命中排除接口、record、匿名类、隐式类、类型参数、编译类及编译文件中的类。名字非空且无构造器，113 通过元素工厂建非物理构造器，有类修饰列表时复制访问级别，173 将包装方法放回类。父、导航目标、文件和名字标识符均来自类。通用 `processDefaultConstructor` 自身也先检查零构造器，开关允许时用 `forceAddResult`，在 MethodCandidatesProcessor 中固定空替换、可访问、无静态问题，直接构造候选。这条路径不会经过 execute 的过滤。

`76d1a4b` 的 `crates/java/src/resolve/constructors.rs::select_constructor` 先取 class_params，再枚举数据库构造器。用类自身 id 表示的隐式构造器只在实参为空时返回该类，其他构造按 applicable 再 choose。`constructor_reference` 又从函数式目标取输入。应保留“类标识符作锚点”“默认构造器方法身份”“调用可否成立”三项事实。下一层为候选容器、静态与可见性、推断和重载选择。
