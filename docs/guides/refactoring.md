# Java 语义重构

先在只读的增强模式下预览。改名使用 preview_refactoring，批量改名使用 batch_refactor 的 preview 选项。提取方法和调整参数使用各自的预览工具，写入前核对完整差异。增强工具只在 --enhanced 下提供。

## 重命名

同名方法用唯一的 contextSnippet、声明位置或上一轮返回的 targetIndex 选定。索引从 1 开始，文件变化后应重新查找。严格模式选中实现方法时，若能确定唯一基方法，resolvedSymbol 指向基方法。默认还会改名所在类中的 Java 重载。要保留其他重载，显式关闭 applyAutomaticRenamers。

```sh
request='{"pathInProject":"src/app/App.java","symbolName":"format","newName":"display","contextSnippet":"format(String s)","applyAutomaticRenamers":false,"preview":true}'
rivo --root . --profile development call rename_refactoring "$request"
```

检查 ok、resolvedSymbol 和 affects 后，将 preview 改为 false，再检查 applied。严格模式会分别统计经由接口和具体实现匹配的引用，同一调用可能重复计数。重叠的文件修改只执行一次。增强模式按唯一引用统计，只改动选中的方法和覆盖关系中的声明及其用法。两种模式都可以自动调整与类同名约定相符的变量。

Java 中继承的成员类型按实际声明定位，例如 `Sub.Ticket` 可以指向 `Base.Ticket`。自动改名开启时，`Ticket ticket` 可能一起变为 `Pass pass`。只想改类型时，传 `applyAutomaticRenamers=false`。多个父接口指向同一个成员类型时仍只有一个目标。多个不同声明同时可见且没有限定名时，先在源码中明确所需的声明，再尝试修改。

类名变化会联动 .run、.idea/runConfigurations 和 .idea/workspace.xml 中可定位的 JVM 启动目标。JUnit 和 TestNG 的方法选择器按声明类匹配。预览只列出发生变化的配置路径，隐藏 XML 中的参数和环境变量。使用字符串动态选择的启动类、用例模式和外部脚本需另行检查。

### Java 重载如何选择

先检查固定参数调用，再检查需要装箱或拆箱的调用，最后才尝试展开可变参数。对于多个能接收相同实参的 Java 方法，各参数类型都足够具体的唯一声明优先。例如传入 ArrayList 时 List 比 Collection 更具体。缺少调用方版本且 Java SE 的继承关系跨版本有变化时，可能无法安全选择。遇到歧义，先用构建文件声明版本或给实参加上显式类型，再重新预览。

推断泛型时保留数组维数，检查变量上的各个交叉上界。编译器推断中的通配符捕获、依赖库泛型实参、目标类型与多方法联立约束仍可能需要实际编译来确认。建议保留改名前的测试结果，对照改名后的构建和测试。

### Java 8 Lambda

按定义位置选中 Lambda 参数可以只改这一处参数和它在 Lambda 体中的用法。单参数、带类型参数、双参数、字段初始化器和嵌套 Lambda 有独立作用域。类型未知时依旧保留参数的声明，避免误改同名字段。

参数类型来自显式类型、声明的函数接口、返回值、目标方法形参或接收器的泛型实参。对于项目自定义的单抽象方法接口，解析继承关系和可确定的类型参数。Java 标准库还使用离线的分版本 [JVM 签名](../../crates/java-se/data/README.md)。常见集合、Stream、Optional 和 Map 操作的参数、链式调用与简单 Lambda 结果可以继续定位到项目方法。调用树按需载入依赖时保留声明位置和泛型信息。

### Java 8 方法引用

重命名 `Message.text(int)` 时，Rivo 从 `IntFunction<String>` 识别 `first::text` 的参数，从 `BiFunction<Message,Integer,String>` 识别 `Message::text` 的接收器和装箱参数。示例中的 `text()` 和 `text(String)` 各有独立用法。见[可运行的样例](../../tests/fixtures/method_reference/Entry.java)。

目标函数接口可以来自声明、赋值、返回、显式转换及部分方法实参。对于类型限定的引用，分别检查静态和实例候选。多个候选仍然可行时阻止改名。流操作上的简单构造器引用可以给出下一步的接收器类型，方法签名修改仍不支持改写这些引用。

遇到同元数的多个标准库重载、依赖不完整、多条返回路径、跨层通配符约束或复杂方法引用时，可能无法推断完整的调用关系。大型重构要结合构建和实际测试核对，特别是依赖只存在于外部 JAR 时。

### Java 8 反射名称

对于 `Api.class.getMethod("load", int.class)`，改名会核对声明者与擦除后的参数类型。无关字符串、同名重载和其他类的同名方法保持原样。`Class.forName("mirror.Root$Member")` 中的外部类和成员类可分别定位。动态参数数组造成重载不确定时会拒绝不安全的改写。字符串拼接和外部配置中的反射名仍需人工核对。

## 提取局部变量

在[示例](../../tests/fixtures/variable/Entry.java)的第 13 行，`compute(n)` 有副作用，原代码调用了两次。下列预览只把第一次调用提取到 `final int initial`。第二次调用仍在 return 语句中。

```sh
request='{"filePath":"Entry.java","startLine":13,"startColumn":16,"endLine":13,"endColumn":26,"newName":"initial"}'
rivo --root tests/fixtures/variable --enhanced call preview_extract_variable "$request"
```

选区按 1 起始的行和 UTF-16 列计算，结束列不包含在内。省略列时选择整行，忽略选区两端的空白。只接受完整表达式。查看返回的 `variable`、`resolvedSymbol` 和 `diff`。在自己的工程里应用时，用同一工程和请求，增加刚审阅的 `planId`，以开发权限调用 `extract_variable`。预览不会改写文件，应用时重建计划并逐项校验引用。

* 使用显式类型，支持 Java 8、数组元素、部分泛型结果、包装类拆箱及数值提升。同包或已导入的短名只有在解析为相同类型时才使用。不会自动修改 import。
* 新声明放在同一块内的当前语句之前。只替换选中的一次求值。短路运算的右侧、条件分支、循环条件以及需要跨过其他可能有副作用的表达式时拒绝提取。可以尝试选取包含这些部分的完整表达式。
* 当前范围是 Java 方法体。赋值和自增、Lambda、匿名类、无法确定独立类型的泛型调用等可能无法提取。工具会报告冲突、类型或求值顺序问题。外部依赖和复杂类型推断依旧需要通过工程编译和测试确认。

## 提取方法

在 [Java 8 样例](../../tests/fixtures/extract/Entry.java) 中，第 13 到 18 行根据数组、局部变量和对象字段计算 result。在仓库根目录可以直接预览。

```sh
request='{"filePath":"Entry.java","startLine":13,"endLine":18,"newName":"accumulate"}'
rivo --root tests/fixtures/extract --enhanced call preview_extract_method "$request"
```

入口会变成 `int result = accumulate(values, offset);`。新方法为 `private int accumulate(int[] values, int offset)`。传参顺序取自局部变量和参数首次在选区内使用的顺序。this、实例字段和静态字段保留在所属类中。移动循环时，内部的 continue 仍由这个循环处理。

* filePath 是相对工程根目录的 Java 源文件路径。选择同一块中的连续完整语句，行号从 1 开始，包含 endLine。可选的 startColumn 和 endColumn 使用从 1 开始的 UTF-16 列，包含开头，排除结尾。留空时选整行，两端空白不影响语句识别。
* parameters 列出新方法形参。output.kind 为 declaration 时调用方保留变量声明，assignment 表示回写已有变量，return 表示保留原方法的返回，void 表示只调用新方法。数组元素和对象内容的修改不要求回写持有该引用的变量。
* 预览返回原方法、新方法签名、diff 和 planId。核对后把相同参数和 planId 交给有写权限的 extract_method。应用过程重建计划，检查所有索引源码、模块 Java 版本、参数、输出与待写文件内容。stale_plan 表示需要重新检查差异。
* 目标限于普通 Java 类的方法。保留静态修饰、泛型上界、声明的异常和可变参数的数组类型。跨作用域跳转、多变量输出、需要推断类型的 var、部分常量、匿名类及局部类等情况会拒绝。选区在 try 内时，考虑将完整 try 语句一起选中。不能提取表达式片段。
* 校验包含语法、控制流和源码引用绑定。第三方父类、注解处理器和动态调用可能影响实际编译或运行。修改后使用项目工具链构建并运行相关测试。

## 调整方法参数

假设接口方法原为 Api.label(String name, int id, int unused)。把 id 放到第一位，保留 name，移除未使用的 unused，并在已有调用点传入 true。

```sh
request='{"symbolFqn":"demo.Api.label(String,int,int)","parameters":[{"from":2},{"from":1},{"name":"show","type":"boolean","defaultValue":true}]}'
rivo --root . --enhanced call preview_change_signature "$request"
```

parameters 表示完整的新参数表。from 从 1 开始，按原声明顺序编号，只能出现一次。原有参数保留名称、类型、注解和修饰符。新增参数支持 boolean、int、long 和 String，defaultValue 对应 JSON 布尔值、相应范围的整数或最多 4096 字节的字符串。新增字符串声明使用完整的 java.lang.String。默认值作为已有调用点的实参写入，不会在方法体内执行表达式。

先核对 ok、resolvedSymbol、newSignature、affects 和 diff。确认内容后，将结果中的 planId 连同原参数交给 change_signature。以下例子用 jq 构造写入参数。

```sh
plan_id='在此填入已审查的 planId'
apply=$(printf '%s' "$request" | jq -c --arg id "$plan_id" '. + {planId: $id}')
rivo --root . --enhanced --profile development call change_signature "$apply"
```

写入端重新扫描源码、解析引用并生成修改，项目路径、索引中的 Java 或 Kotlin 源码、模块 Java 版本、请求或修改结果改变都会影响 planId。收到 stale_plan 时需要重新预览。通过校验后调用项目事务，写入前再次比对各个待修改文件。外部编辑器没有参与 Rivo 的项目锁，事务期间不要并行改动该工程。成功后检查 applied，再用 validate_changes 或项目自己的构建验证。

## 行为和限制

* 目标为 Java 源码方法。按覆盖关系同步项目内接口和实现，包括参数名不同的实现。支持已解析的 Java 调用、Kotlin 位置实参、嵌套调用、Java 块注释及普通 Javadoc 中连续的多行 @param。不会自动编造新参数的业务说明。
* 依据语法树边界移动片段，再次解析并检查仍存在的引用和同名重载。移动或删除存在副作用的实参可能改变求值顺序，先提取到类型明确的局部变量。删掉仍在使用的参数、新参数遮蔽已有变量、旧调用改变绑定时拒绝改动。
* 不支持构造器、可变参数、Kotlin 声明、别名导入、尾随 Lambda、方法引用和自动修改 MyBatis 参数绑定。遇到可识别的隐式实现和外部覆盖关系会停止，错误含类别、处理建议和可用的定位信息。
* 仅分析配置根目录内可索引的源码。反射、依赖 JAR 的调用方、动态代理、复杂泛型与函数式接口、注解处理器和 Kotlin 合成属性可能超出当前解析范围。公开 API 改动应单独评估二进制兼容性。
