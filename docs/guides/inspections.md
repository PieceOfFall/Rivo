# Java 文件检查

`get_file_problems` 默认只返回错误。需要检查潜在空指针或未使用声明时，明确设置 `errorsOnly` 为 false。按文件调用使用 `errors` 数组。批量调用 `lint_files` 返回每个文件的 `problems` 和可用的检查编号。

```sh
rivo --root /path/to/project call get_file_problems \
  '{"filePath":"src/Example.java","errorsOnly":false}'
rivo --root /path/to/project call lint_files \
  '{"files":["src/Example.java"],"min_severity":"strong_warning"}'
```

两个工具都可在只读配置下运行。分行和列号从 1 开始，列按 UTF-16 码元计数。严格模式的批量结果会省略没有问题的文件。增强模式用完整文件列表方便核对覆盖范围。出现 `more`、`timedOut` 或 `notAnalyzedReason` 时，应先缩小批次或处理未检查的文件。

| min_severity | 包含的结果 |
| --- | --- |
| `error` | 错误和已提升为错误的检查 |
| `strong_warning` | 上述结果及普通警告 |
| `warning` | 全部结果，包括弱警告和调试建议 |

## 判断空值

以下 Java 8 代码只有输入不为空时才应该访问字符串。

```java
public class Example {
    public static void main(String[] args) {
        String text = args.length == 0 ? null : args[0];
        System.out.print(text.length());
    }
}
```

没有命令行参数时，调用 length 会抛出 NullPointerException。默认检查配置下，`DataFlowIssue` 指向第 4 行的 length。先判断 `text == null` 并提前返回，调用路径上就消除了这个风险。在相反的分支上访问空值时，说明会从 may 变成 will。缺少非空注解本身不会触发提示。

`ConstantValue` 还检查已经确定结果的空值比较。条件恒定通常是普通警告，变量当前值确定为空的提示是弱警告。`unused` 包括部分未使用的类、方法、字段、局部变量和参数。使用反射、依赖注入、序列化或生成代码时，应先核对实际调用方。

### 未使用的方法和构造器

`unused` 会检查参数是否在本方法中被读取，包括在 Lambda 中捕获的参数。Java 8 的有效 `main` 和覆写方法保留约定的参数。对常见的公开方法名，跨文件查找可能因候选文件过多而停止，参数检查仍可独立执行。

```java
import java.util.function.IntFunction;

class RecordKey {
    RecordKey(int id) { System.out.print(id); }
    RecordKey(String name) { System.out.print(name); }

    static IntFunction<RecordKey> factory() {
        return RecordKey::new;
    }
}
```

`IntFunction` 提供一个 `int` 参数。只看这个工程，构造引用使用了第一个构造器，第二个构造器会得到未使用提示。若类只有一个非私有构造器，还会结合类本身的引用来判断。反射和框架注入可能在运行时选择其他构造器，删除前请先核对调用方。

## 注解与检查配置

识别已解析的 Java 源码中 JetBrains 和 Spring 的部分方法契约。例如 `@Contract("null -> true")` 表示当方法返回 false 时，可以排除参数为 null。返回 true 时还需要检查其他可能。分析不执行该方法。

项目可以在 `.idea/inspectionProfiles` 选择配置并调整已支持检查的等级。确认某条提示不适用后，可在语句前使用 `//noinspection DataFlowIssue`，或在方法上写 `@SuppressWarnings("DataFlowIssue")`。避免大范围关闭检查。

检查使用项目设置的语言级别和编译依赖。请为旧项目核对 [JDK 8 配置](java8.md)。遇到复杂异常处理、框架边界、重载歧义或未加载的依赖，仍应通过编译和测试验证。已对照的样例与差异见[兼容性记录](../MCP_COMPATIBILITY.md#java-空值检查)。

## 参数、数组和断言

JSpecify 的类型注解从 Java 8 就可以使用。以下声明的含义不同。

| 方法返回类型 | 访问前需要留意的位置 |
|---|---|
| `@Nullable String[]` | 数组元素，取出后调用方法前先判空 |
| `String @Nullable []` | 数组本身，访问 length 或取元素前先判空 |
| `String [] @Nullable []` | 二维数组中的每一行 |

方法入口读取可识别的参数注解。返回值声明了非空约束时，也会检查 return 表达式。需注意注解本身不会阻止调用者传入 null。

判空后读取同一数组元素时，检查器识别十进制常数和未改变的局部变量下标。例如 `if (a[i] != null) return a[i].length();` 中的 `length()` 有判空保护。修改 `i`、写入可能重叠的元素、调用未知方法或进入延迟执行的 Lambda 后，不能沿用该结论。启用 `--enhanced` 后还跟踪方法返回数组的元素。

JUnit 的判空断言、Spring 的失败契约和 AssertJ 的部分链式断言能够帮助排除正常返回后的空值。严格模式识别类路径上的 Spring 5 和 AssertJ 3 二进制库。增强模式还能根据明确的 AssertJ 导入和最小源码声明分析断言链。断言的对象、导入和中间方法必须可识别。断言过程中重新赋值、使用不同对象或分支绕过断言时，检查器不会直接认定变量非空。

在 JUnit 4 和 JUnit Jupiter 中，`assertTrue(x != null)` 可以写为 `assertNotNull(x)`。检查器使用 `SimplifiableAssertion` 给出此类建议，保留原有的空值推断。

## 赋值和局部变量

例如下面的 `count` 初始值在到达 `return` 之前就被替换了。

```java
int count = 0;
if (ready) count = size();
else return -1;
return count;
```

`UnusedAssignment` 会指出初值 `0`。去掉 `else return -1;` 后，条件为假时需要读取初值，提示随之消失。其他提示包括从未使用或只写未读的变量（`unused`）、直接返回或抛出的临时变量以及未被重新赋值的别名（`UnnecessaryLocalVariable`）、可改为局部变量的参数（`ParameterCanBeLocal`）和自身赋值（`SillyAssignment`）。

这些检查不会自动改写源码。即使写入的值没有被读取，右侧的方法调用仍可能有副作用或抛出异常。合并别名也可能影响静态类型、重载选择和拆箱时机。根据提示修改后应重新编译并运行对应测试。

## 调用结果未使用

下面三行代码中，第一行没有保存去掉首尾空格的结果。后两行都有可观察的作用。

```java
text.trim();
text = text.trim();
buffer.append(text);
```

对第一行，`lint_files` 在 `warning` 级别返回 `IgnoreResultOfCall`，列号指向 `trim`。检查器根据声明和重载判断，覆盖部分标准库方法、显式的 `@CheckReturnValue` 和 `@Contract(pure = true)`，以及同一文件中静态可确定的简单字段读取。解析失败或重载有歧义时可能没有提示。调用抛出的异常仍可能有意义，例如用 `Integer.parseInt` 验证输入并捕获 `NumberFormatException` 时，检查器允许忽略返回值。

Java 8 的表达式 Lambda 需结合目标类型检查。`Consumer<String> c = s -> s.trim();` 会丢弃结果，`Function<String, String> f = s -> s.trim();` 则把结果交给调用者。若确认需要舍弃某次调用的结果，可在上一行写 `//noinspection ResultOfMethodCallIgnored`。这是 IDEA 识别的抑制名称，检查配置使用 `IgnoreResultOfCall`。

## 只有 JAR 的依赖

Java 8 工程不必先下载依赖源码。只要检查器能在模块类路径上找到对应 JAR，就可以读取类、成员、参数和类型上的部分注解，包括 `RetentionPolicy.CLASS` 和 `RUNTIME`。不会运行依赖里的代码或注解处理器。

* 调用方按实际重载使用 JetBrains 和 Spring 的部分 `@Contract`、常见空值注解和返回值约束。方法上的 `@CanIgnoreReturnValue` 可覆盖类上的 `@CheckReturnValue`。
* `String @NonNull []` 约束数组，`@NonNull String[]` 中只适用于类型的 JSpecify 注解约束元素。泛型实参、通配符上界及内部类型上的注解不会移到外层。
* `Deprecation` 定位到实际使用的弃用类型、成员或重载。用 `@SuppressWarnings("deprecation")` 抑制。对于只含静态成员的部分工具类，检查器也会提示 `InstantiationOfUtilityClass`。

类文件未保存的源码注解无法恢复。参数表与实际描述符长度不一致、需要猜测隐藏参数位置、类型层次无法确定和部分复杂契约不参与推断。

## 数组、锁和标识符

`CStyleArrayDeclaration` 指向写在声明名称后面的维度。比如 Java 8 的 `for (String[] row[] : records)` 中，`row` 仍然是二维数组。把括号移到名称前时，要保留两组维度和各自的类型注解。

`SynchronizationOnLocalVariableOrMethodParameter` 区分当前方法的参数、局部变量、外层捕获值和字段。局部变量只从字段或访问器取值一次时，可以指向共享锁。重新赋值后需重新判断。没有警告并不能证明并发代码正确。

`NonAsciiCharacters` 检查 Java 标识符，排除注释和字符串。直接书写的非 ASCII 字符在 Java 中可以合法使用。项目使用中文命名时，可以在检查配置里调整该规则的等级。对于常见的标识符 Unicode 转义，索引使用解码后的名字，引用位置保留源文件中的字节范围。重命名 `计算` 会检查同一声明绑定的 `\u8ba1\u7b97`。该支持限于可识别的标识符转义，不涵盖用转义构造关键字、分隔符或换行的所有情况。

## 控制流

* `DuplicateCondition` 比较相邻的退出条件和嵌套分支，支持两边互换的等价比较。自增、赋值、可变字段和未知调用会限制判断范围。重复写法与 `ConstantValue` 表示的已知真假分开报告。
* `LoopStatementsThatDontLoop` 检查能否执行下一次迭代。`LoopConditionNotUpdatedInsideLoop` 关注条件中使用的局部变量和参数。分析会考虑更新表达式、带标签的跳转和正常退出。无限循环检查仅覆盖能判断的显式条件。
* `SwitchStatementWithTooFewBranches` 分别计算每层 switch 的标签，区分只有 default 和没有任何标签。返回值位置的 switch 表达式采用单独的语义。
* 单行抑制注释作用于后面的语法结构。配置 `EmptyStatementBody` 时，在源码中使用 `//noinspection StatementWithEmptyBody`。同一行的下一条独立语句仍会检查。

## 字符串与集合

`SizeReplaceableByIsEmpty` 先查接收者的零参数方法。Java 8 的 `String` 有 `isEmpty()`，Java 8 的 `CharSequence` 和 `StringBuilder` 没有这个方法。严格模式保留参考 IDE 对某些自定义方法的只读提示。增强模式会额外检查返回类型是否为 `boolean` 或 `Boolean`。自定义容器的两个方法是否语义等价仍需由使用者确认。

`StringOperationCanBeSimplified` 检查部分冗余字符串构造、`toString()` 和截取操作。`ReplaceAllNonRegex` 同时检查模式和替换文本，避免把正则表达式或替换串中的分组引用当作普通文本。所有提示均为只读结果。可通过[对照样例和 JDK 8 检查脚本](../TEST_STRATEGY.md#java-8-声明控制流与字符串)复现。

### 空集合、别名和删除重载

```java
import java.util.ArrayList;
import java.util.List;

class Example {
    static void update() {
        List<Integer> items = new ArrayList<>(16);
        items.remove(Integer.valueOf(0));
        items.remove(0);
    }
}
```

初始容量 16 不会创建元素。按值删除没有效果，按索引删除则会越界。两处都有 `RedundantOperationOnEmptyContainer`，第二处还会报告 `DataFlowIssue`。复制其他集合时不能假定初始大小为零。一次确定执行的 `clear()` 可以恢复空集合判断。对于局部变量，`MismatchedCollectionQueryUpdate` 还会检查是否只有写入、只有查询，或一直在空集合上做无效更新。

### 入口、退出和控制台

* 在 Java 8 工程中，`ConfusingMainMethod` 会提示无法用作标准入口的 `main`。有效的入口可以用 `String[]` 或 `String...` 接收参数。
* `UnnecessaryReturn` 检查去掉无返回值的 `return` 后是否仍会退出同一个方法、构造器或 Lambda。`finally` 内的返回另由 `ReturnFromFinallyBlock` 提示。
* 检查配置中的 `UnnecessaryReturn` 对应源码抑制名 `UnnecessaryReturnStatement`，可使用 `//noinspection UnnecessaryReturnStatement` 抑制紧随其后的语句。
* `ImplicitArrayToString` 检查输出流实际收到的数组类型。打印 `int[]` 会看到对象标识，可以用 `Arrays.toString(values)` 查看元素。打印一维 `char[]` 有单独的重载。
* `JavaPrintToLogpoint` 是调试建议。它会检查 `System.out.println` 所在的语句和分支，保留可定位的执行位置。
