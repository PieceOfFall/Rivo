# 从 Java 文件作用域到候选的导入来源

IU-263.8311.190。方法位置取 `intellij.java.psi.impl.jar`、`intellij.java.psi.jar`、前后端共享实现及 Java 代码服务对应的同版类。这里讨论 `PsiJavaFileBaseImpl.processDeclarations` 进入文件层后的处理。调用方先在词法作用域、限定符、成员和继承层遇到的结果可能已经让处理器停止。

## 显式声明

文件持有三种独立缓存。`myCachedDeclarations` 在物理文件上依赖 PSI 全局修改计数，非物理文件还依赖所在文件。`myCachedImplicitImportedElements` 依赖所在文件。`myResolveCache` 用于按需声明，由 `MyCacheBuilder` 构建，依赖全局修改计数和文件。`subtreeChanged` 还会清空包名，`setOriginalFile` 会经 `clearCaches` 清掉语言级别键。

1. `findEnumeratedDeclarations` 收集本文件非隐式且有名字的类、非星号普通导入的短名、隐式和显式静态导入的非空引用名。按这三组键合成有序去重目录。每个名字对应延迟计算的声明集合。`processDeclarations` 有 NameHint 时只取该名字，否则串接所有项。
2. `findExplicitDeclarations` 先放本文件的类，来源为 null。普通导入在 136 调 `resolve`，目标为类或为空时保留元素和语句。静态导入有引用时在 232 调 `multiResolve(false)`，没有候选时保留空目标和语句，有候选时记录命名元素。350 按结果中的 element 去重。两条导入指向同一元素时，保留下来的上下文会决定哪个 import 被记为使用。
3. `MyResolveCacheProcessor.process` 在 21 先发 `SET_CURRENT_FILE_CONTEXT` 事件，参数是声明来源。空目标在 39 交 `executeForUnresolved`。普通导入引入类且它的外层类带类型参数时，先为外层类构造 raw substitutor 再于 105 执行。其他项在 120 直接使用已有状态。
4. `processDeclarations` 的 127 询问处理器是否继续。返回 false 立即结束。`ClassResolverProcessor.executeForUnresolved` 在 30 确认非星号导入，50 比较短名。查询名相等则 57 返回 false，阻止下层候选掩盖这条无法解析的显式导入。其他情况 59 继续。

## 按需声明和缓存

`processDeclarations` 的 136 至 173 要求处理器为 `ClassResolverProcessor`、文件开启批量引用处理或按需缓存已有有效值、且位置不在 Javadoc 中。命中时按名字或全表交 `MyResolveCacheProcessor`。`MyCacheBuilder.compute` 用文件自身作为位置、初始状态和 `SymbolCollectingProcessor` 执行按需查找。收集器记录当时的文件上下文，只收有效且确有名字的元素。普通路径在 224 使用真实引用位置与实际处理器。

`processOnDemandPackages` 读取 ElementClassHint，缺省允许类。任一阶段返回 false 都不再去下一阶段。以下为调用偏移。

| 偏移 | 阶段 | 处理方式 |
|---:|---|---|
| 75 | 当前包 | 要求允许类。将文件上下文设为 null，查当前包并处理声明。非空包名限制 ElementClassHint 为类。 |
| 97 | 静态星号 | 无需允许类。先隐式再显式，解析目标类，设置上下文为语句。用静态过滤器处理成员，不附加类型替换。 |
| 114 | 普通星号 | 要求允许类。只处理星号导入。成功解析才写入语句上下文并访问包、类或模块。 |
| 131 | 模块导入 | 要求允许类。先隐式再显式模块导入。解析成功才设置语句上下文，委托模块枚举类。 |
| 148 | 隐式包 | 要求允许类。清空文件上下文。Java 文件的隐式包为 `java.lang`，额外按语言级别过滤。 |

* `StaticImportFilteringProcessor.execute` 只转发具有 static 修饰符的成员。同名显式结果若有同种声明，跳过该星号成员。类、方法、字段分开判定。方法处理器遇到接口静态方法时，星号静态导入的目标类还必须与声明接口等价。最后按元素集合首次加入才转发。
* `processOnDemandTarget` 对包走包声明，对类只枚举其内部类，目标类有泛型时使用 raw substitutor。对模块仅允许类。意外类型会被记录为错误。
* `PsiImplUtil.getImplicitImports` 按 JavaFeature 处理字符串模板的 STR、单一隐式类适用的 java.io.IO 星号和 java.base 模块。IO 星号要求支持隐式类导入且还没有 JAVA_LANG_IO，java.base 要求同时具备模块导入功能。`JavaLangClassesFilter` 在 `java.lang` 下分别检查 MatchException、Module、ModuleLayer、ProcessHandle、Record、ScopedValue、WrongThreadException 的最低语言级别。不能由当前 SDK 是否包含类直接决定。
* `SymbolCollectingProcessor` 缓存候选时保存 `ResultWithContext`，再次迭代时重发上下文事件。`CandidateInfo.getCurrentFileResolveScope` 直接返回保存字段。类、变量、方法分别由 `ClassResolverProcessor`、`VariableResolverProcessor` 和 `MethodsProcessor` 接受事件。`MethodCandidatesProcessor.createCandidateInfo` 连同参数、替换、可访问性、静态问题和 varargs 模式向下传来源。`CandidateInfo.equals/hashCode` 也使用该上下文。

## 类候选何时获胜

`ClassResolverProcessor` 保存查询名、文件、位置及限定符推得的 access class。带自定义可见性检查器的 Java 片段采用空位置。`execute` 忽略非类和不同短名。检查可访问性后，有既有候选且新类有全名时，从后向前依次比较。`dominates` 的方向是新候选相对已有候选。

1. 47 比较全名。相同则保留已有结果。若存在 access class 且两者外层类不同，优先属于 access class 的成员。
2. 若原候选外层类继承新候选外层类、新候选并非来自导入，且不构成继承歧义，保留原候选。歧义检查涉及接口、当前位置最近类及外层类是否直接继承新候选外层类。匿名类的基类引用先跳到外层。
3. 比较可访问性。除已有的 accessibility 结果外，private 类还要在位置的外层类链上找到其声明容器。接着优先有包名者，再优先非按需导入者。文件上下文确实是 import 时询问该语句是否星号，否则根据上下文文件隐式包和同包关系判断。
4. 在 344 核对 `PACKAGE_IMPORTS_SHADOW_MODULE_IMPORTS`。功能可用时，包的按需导入可以压过模块导入。其余不可区分的候选并存，不取任意一个代替歧义。
5. 外层 `execute` 的 168 比较、182 放弃新候选或 197 删除旧候选。272 构造 `ClassCandidateInfo` 携带上下文，283 使已算结果失效。不可访问候选允许继续。可访问的 private 候选若当前位置的类不是目标祖先，也继续。其余可访问候选只在当前上下文为按需导入语句时继续。这个继续条件与 `dominates` 内使用的同包判断各有用途。
6. `getResult` 在同时遇到能访问和不能访问的候选时，于 67 移除不能访问的项，再保存数组。无候选返回空数组。后面取唯一结果或保留全组由具体解析 API 决定。

## Rust 对应

`76d1a4b` 的 `crates/java/src/resolve/types/qualification.rs` 中 `lookup_name` 处理显式短名、当前包、继承和星号导入，星号结果允许多处命中同一个全名。`api/fields.rs` 的 `imported_field` 处理静态字段。`resolve/mod.rs` 中 `Resolved` 含定义、只读恢复目标、类型和歧义列表，没有与上述文件上下文对应的 import 语句字段。只缓存最终全名无法恢复是哪个入口选中了同一个声明。该区别会直接影响[未用导入](unused-imports.md)，对其他工具还需分别跟踪它们请求的解析模式和选取结果。
