# HardcodedContracts 的分派与内置条件

IU-263.8311.190。[契约入口](method-contracts.md)在 `HardcodedContracts.getHardcodedContracts` 先取 owner。无类、44 判定所在文件为注入片段、无类限定名均返回空表。ArrayBlockingQueue 的三参构造器单独处理，首参小于第三参集合大小或首参不大于零均失败。其他在 163 查 `HARDCODED_CONTRACTS.mapFirst(method)`。

`CallMapper.register` 把 handler 按 matcher 声明的每个名字追加进对应的 ArrayList。`mapFirst(PsiMethod)` 按方法名查表，逐项 61 调 `CallHandler.applyMethod`，其 5 先 methodMatches，17、18 以 null 调转换函数。首个非空 provider 就返回。然后 181 才以真实的可选 call 和声明参数数目调用 provider。195 对任何非 null 列表都直接返回，包括空列表。provider 返回 null 后走外层分支，不重试同名表的下一项。

## 静态初始化注册表

逐条对照 `HardcodedContracts.<clinit>` 的 `CallMapper.register` 指令偏移。a、b、c 为前三个实参，q 为调用接收方。表中的“失败”是返回 FAIL 的契约。“否则”表示另有无条件契约，没有写“否则”的行只提供列出的约束。类名按 Java 标准包简写。实例匹配用所属类与继承检查，静态匹配用全限定名。参数数与参数类型匹配见[调用匹配](call-type-nullability.md)。

| 顺序 | 偏移 | 匹配 | 按顺序给出的事实 |
|---|---|---|---|
| 1 | 334 | Guava Preconditions.checkNotNull、Objects.requireNonNull | 参数非空表时 a 为 null 失败，否则返回 a。无形参的 provider 给 null |
| 2 | 364 | Guava Preconditions.checkArgument、checkState | 有形参时 a 为 false 失败。无形参给 null |
| 3 | 406 | String.charAt、codePointAt，1 参 | a ≥ q 长度失败 |
| 4 | 473 | String.substring，1 或 2 参，subSequence，2 参 | a 大于长度失败。双参另检 b 大于长度、a 大于 b |
| 5 | 505 | String.isEmpty，0 参 | 长度为零返回 true，否则 false |
| 6 | 579 | Guava Strings.emptyToNull(String) | a 长度为零返回 null，否则 a |
| 7 | 671 | Guava Strings.isNullOrEmpty(String) | a 为 null 或长度为零返回 true，否则 false |
| 8 | 718 | String.isBlank，0 参 | 长度为零返回 true |
| 9 | 781 | Collection、Map 的 isEmpty，0 参 | 大小为零返回 true，否则 false |
| 10 | 813 | String.equalsIgnoreCase，1 参 | a 为 null 或长度不同返回 false |
| 11 | 927 | Set、List、Map 的 equals(Object) | a 为 null 或大小不同返回 false |
| 12 | 1011 | Collection.contains、Map.containsKey、containsValue，1 参 | q 大小为零返回 false |
| 13 | 1068 | Set.add，1 参 | q 大小为零返回 true |
| 14 | 1119 | List.get、remove，参数 int | a ≥ q 大小失败 |
| 15 | 1234 | SortedSet.first、last，Deque.getFirst、getLast，Queue.element，0 参 | q 大小为零失败 |
| 16 | 1289 | Arrays.fill、parallelPrefix、parallelSort、sort、spliterator、stream | 至少 3 参才给数组范围契约 |
| 17 | 1313 | Arrays.binarySearch | 至少 4 参才给数组范围契约 |
| 18 | 1351 | Mockito ArgumentMatchers.argThat、assertArg，1 参 | ANY 条件返回 ANY |
| 19 | 1436 | Queue.peek、poll，Deque.peekFirst、peekLast、pollFirst、pollLast，0 参 | 大小为零返回 null，否则 ANY |
| 20 | 1603 | Math.max 的 int 或 long 同型二参，Integer.max(int,int)，Long.max(long,long) | a 大于 b 返回 a，否则 b |
| 21 | 1770 | 上一行对应的 min | a 小于 b 返回 a，否则 b |
| 22 | 1893 | Math.clamp，三个 long | b 大于 c 失败。a 小于 b 返回 b，大于 c 返回 c，否则 a |
| 23 | 2085 | Math.clamp，三个 float 或三个 double | 先检查 b、c 各自与自身不等则失败，再做上一行 |
| 24 | 2198 | String.startsWith、endsWith、contains | a 长度为零或 a 等于 q 时 true，q 比 a 短时 false |
| 25 | 2235 | Object.equals(Object) | 取决于接收方类型，见下文 |
| 26 | 2296 | Objects.equals、Guava Objects.equal，2 参 | 取决于首参类型，见下文 |
| 27 | 2402 | Arrays.equals、deepEquals，2 参 | a 等于 b 返回 true，单侧为 null 或长度不同返回 false |
| 28 | 2417 | 枚举 static values，0 参 | 返回 new |
| 29 | 2441 | System.arraycopy | 复制位置和长度的七个失败条件，见下文 |
| 30 | 2663 | 时间类型的 isAfter 或 Date.after | q 大于 a 返回 true，否则 false |
| 31 | 2885 | 时间类型的 isBefore 或 Date.before | q 小于 a 返回 true，否则 false |
| 32 | 2900 | BaseStream.parallel、sequential，0 参 | 返回 this |
| 33 | 2995 | Character.isSurrogate，1 参 | D800 至 DFFF 闭区间内 true，外部 false |
| 34 | 3090 | Character.isHighSurrogate，1 参 | D800 至 DBFF |
| 35 | 3185 | Character.isLowSurrogate，1 参 | DC00 至 DFFF |
| 36 | 3280 | Character.isSupplementaryCodePoint，1 参 | 65536 至 1114111 |
| 37 | 3373 | Character.isValidCodePoint，1 参 | 0 至 1114111 |
| 38 | 3466 | Character.isBmpCodePoint，1 参 | 0 至 65535 |
| 39 | 3549 | Spring CollectionUtils.isEmpty，1 参 | a 为 null 或大小为零时 true，否则 false |
| 40 | 3592 | TimeUnit.convert，2 参 | q 等于 b 时返回 a |

## 表内使用的辅助判断

* 第 3、4、14 项的 `specialFieldRangeContract` 对指定关系取反，再比较实参与接收方的特殊字段。这些条目自身没有生成索引小于零的契约。第 16、17 项依次检查 b 大于数组 a 长度、c 大于其长度、b 大于 c，均失败。第 29 项依次检查源起点大于源长度、目标起点大于目标长度、源起点负、目标起点负、复制长度负、复制长度超过源长度、复制长度超过目标长度。
* 第 25、26 项分别查看显式接收者和第一个实参类型。已知为数组、枚举、Class，或 `TypeConstraints.exact(type).isComparedByEquals` 成立时，先给两端相等返回 true，再给无条件 false。普通精确类对 String 和 primitive 包装类开启此标志。`exact` 先规范化捕获、通配和形参界，结果不可实例化时返回 BOTTOM。没有上述类型证据时，实例版依次给出 a 为空时 false、q 与 a 相等时 true。静态版依次给出 a 与 b 相等时 true、两种单侧为空时 false。
* 第 30、31 项对应 java.time 的 LocalDate、LocalTime、OffsetTime、OffsetDateTime、ZonedDateTime、LocalDateTime、Year、YearMonth 和 java.util.Date。第 33 至 38 项是先给低端越界 false，再给高端越界 false，最后无条件 true。
* `SpecialField.getEmptyContracts` 比较接收方的字段和零，给 true 后补默认 false。`getEqualsContracts` 先处理参数为空，再比较两边特殊字段不相等，均给 false。它们不会单凭字段相等给 true。

## 表外顺序

未得到非 null 列表，转向以下分派。所有这些方法判断的是声明，不按项目中遇到的请求字符串选择。

1. Apache Commons Lang 2、3 的 Validate 和 Spring 的 org.springframework.util.Assert 单独处理。有参数时 isTrue 或 state 的首参为 false 失败。notNull 的首参为 null 失败，返回非 void 时再补默认返回首参。其余返回空列表。
2. 387、395 判断 JUnit 与 TestNG，另含 org.hamcrest.MatcherAssert 和 org.hamcrest.junit.MatcherAssert。430 进入断言分支，细节见下。
3. 435 的 `TypeUtils.isOptional` 仅认 JDK Optional、OptionalInt、OptionalLong、OptionalDouble 与 Guava Optional。JDK 的 get、getAsInt、getAsLong、getAsDouble 要求对应精确类的零参实例，Guava 的 get 用实例继承匹配。命中这些 getter 或名字为 orElseThrow，内容值为 null 则失败。零参 isPresent 在内容为空时 false 否则 true，isEmpty 方向相反。
4. 非上述 Optional 时，559 的 `MethodUtils.isEquals` 只检查名字 equals、单个 Object 形参和 boolean 返回，给出 null 参数返回 false。其他均为空。

## 断言和匹配器

有真实调用且方法名为 assertThat、assumeThat 或 that，就在 `handleTestFrameworks` 的 38 先调 `handleAssertThat`。要求实参与声明参数等长。从第二个实参起，在 38 取第一个能识别的匹配条件，以它**前一项**为约束位置，85 返回单条 FAIL。

`constraintFromMatcher` 要求方法调用表达式，按引用名做 typeSwitch。对照 `javap -v` 的 BootstrapMethods 和 52 的 invokedynamic 核对以下 29 个标签。此处的方法名匹配只在上面已识别框架、已定位断言的路径中发生。

* 0 至 23 包括 `array`、`arrayWithSize`、`arrayContaining`、`arrayContainingInAnyOrder`、`contains`、`containsInAnyOrder`、`containsString`、`endsWith`、`startsWith`、`stringContainsInOrder`、`empty`、`emptyArray`、`emptyCollectionOf`、`emptyIterable`、`emptyIterableOf`、`hasEntry`、`hasItem`、`hasItems`、`hasKey`、`hasProperty`、`hasSize`、`hasToString`、`hasValue`、`hasXPath`。正向给 null 时失败，取反则不推断。
* 24、25 是 notNullValue 和 nullValue，失败条件分别为 null 和 !null，取反则交换。26 的 equalTo 要求单实参，在 250 转字面量。27 的 not 在 280 反转标志递归。28 的 is 在 302 先递归，失败才 317 转字面量。后两者也要求单实参。
* 去括号后只认字面量。值为 null 时失败条件为 !null，true 时为 false，false 时为 true，取反则反过来。其他没有约束。

剩余路径中，JUnit 包含 junit.framework.、org.junit. 两个前缀和 org.testng.AssertJUnit，TestNG 使用 org.testng. 前缀并排除 AssertJUnit。两类之外直接空表。fail 无条件失败。JUnit 的 assertInstanceOf 以第二个参数为准，非空给非空，空给失败。其他零参返回空，TestNG 与 org.junit.jupiter. 检查首参，其余检查末参。boolean 形参时 assertTrue、assumeTrue 遇 false 失败，assertFalse、assumeFalse 遇 true 失败。Object 形参时 assertNull 遇非空失败，assertNotNull 遇空失败。

## Rust 对照与范围

`crates/inspect/src/flow/nulls/guards.rs`、`reads.rs` 和 `contracts/assertions.rs` 含 Objects 和断言处理。本文核对了本构建此类的 40 个注册位置和表外分派。匹配成功、契约被[外层选择](method-contracts.md)、条件在控制流中成立及最终诊断是不同判断。仍需核查每种特殊字段的值来源、契约实际解释、纯度与泄漏、检查器如何展示结论。
