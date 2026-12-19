# Rivo ↔ IntelliJ IDEA 2026.3.1 对齐攻克交接文档

> **【交接强制指令】下一个接手的 Agent 在完整阅读本文档并掌握现状、工具链与待办项后，必须删除根目录下的本交接文档 `HANDOFF.md`（勿长期保留在仓库中）。**

---

## 1. 当前目标与硬性约束

- **核心目标**：将 Rivo 的 MCP 工具调用结果与 **IntelliJ IDEA 2026.3.1（`IU-263.8311.190`）** 做到高度一致，同时保持 Rust 的低延迟与低内存占用优势。
- **根本对齐原则（强制）**：
  - 发现 Rivo 与 IDEA 2026.3.1 结果存在差异时，**必须从最根本的 IDEA 实现逻辑开始逆向**（通过 REA / IDEA 自带 Fernflower 反编译 IDEA 2026.3.1 字节码，定位首个分歧点与触发条件），再**用纯 Rust 重新表达该逻辑**；若 Rivo 原有实现结构不便于接入 IDEA 逻辑，应直接重构 Rivo 对应模块，**严禁按样例名称、包名或预期输出打补丁**。
  - Rivo 核心代码全部保持 **Rust stable（Edition 2024）**、**零 `unsafe`**，不引入常驻 JVM / Node / Python；如遇无法避免必须使用 JDI 等外部运行时的场景，须先征得用户同意。
  - 严格遵守 [AGENTS.md](AGENTS.md)：`.java` 仅作测试输入；不得删除有效断言；不得提交 `.rivo-work/`、本地样本、构建产物或凭据。
- **当前进度**：已完成 macOS 跨平台适配及 Round 1–Round 9 的多轮 IDEA 2026.3.1 深度逆向对齐。

---

## 2. 已测试的 4 个真实开源 Java 仓库

本地测试仓库均位于 `/Users/fall/workspace/projects/Java/`（位于 Rivo 仓库之外，未提交 Git），均对照 **IDEA 2026.3.1（`IU-263.8311.190`）** 的真实 MCP 输出：

| 仓库 | 本地路径 | 规模 / 类型 | 测试集类型与覆盖 | 当前对齐度（Round 9 实测） |
| --- | --- | --- | --- | --- |
| **spring-petclinic** | `/Users/fall/workspace/projects/Java/spring-petclinic` | Spring Boot + JPA 示例工程 | ① 全工具套件 82 请求<br>② 盲测 67 未见请求（44 文件 + 23 符号） | 盲测 `get_file_problems`：**19 matched / 0 FP（100.0% Precision，核心 Java 100% Recall**；11 FN 全为 Ultimate JPA 表/列检查）<br>盲测 `get_symbol_info`：**23/23（0 real diffs）**<br>全工具套件：61/82 exact（74.4%） |
| **RuoYi** | `/Users/fall/workspace/projects/Java/RuoYi` | 多模块 Spring Boot + Shiro + MyBatis 后台系统 | ① 全工具套件 74 请求<br>② 盲测 85 未见请求（40 文件 + 30 符号 + 15 调用图） | 盲测 `get_file_problems`：**194 matched / 0 FP（100.0% Precision，核心 Java 97.5% Recall**；45 FN 为 Ultimate Spring MVC 视图/字段注入）<br>盲测 `get_symbol_info`：**30/30（0 real diffs）**<br>盲测 `analyze_calls`：**15/15 exact**<br>全工具套件：48/74 exact（64.9%） |
| **mybatis-3** | `/Users/fall/workspace/projects/Java/mybatis-3` | 经典 ORM 框架 | 全工具套件 67 请求（含反射/泛型/复杂 Java 检查） | 全工具套件：41/67 exact（61.2%），`get_symbol_info` 15/17 exact，`analyze_calls` 6/7 exact |
| **apache/commons-lang** | `/Users/fall/workspace/projects/Java/commons-lang` | 663 个 Java 文件，高密度泛型/Javadoc/位运算/弃用/边界语法 | 盲测 210 未见请求（120 文件 + 60 符号 + 30 调用图） | 盲测 `get_file_problems`：**467 matched / 0 FP / 40 FN（100.0% Precision，92.1% Recall**；101/120 exact，104/120 set-exact；扣除 22 条跨文件查重后核心 Java Recall **96.3%**）<br>盲测 `get_symbol_info`：**52/60（86.7%，`real_diffs` 从 34 降至 8）**<br>盲测 `analyze_calls`：**27/30 exact** |

**3 仓跨库盲测汇总（Round 9 实测）**：
- `get_file_problems`（204 个未见文件）：**680 matched / 0 FP = 100.00% Precision**
- `get_symbol_info`（113 个未见符号）：**105/113 = 92.9% 实质完全一致**（其余 8 项仅存在于 `commons-lang`；注：IDEA 中文区环境会输出 `www.jetbrains.com.cn/en-us/` 帮助链接，脚本已将其与实质差异区分统计）
- `analyze_calls`（45 个未见方法）：**42/45 = 93.3% exact**

---

## 3. 现阶段性能与内存对比（全部为本机实测数据）

测试环境：macOS arm64，Rivo 使用 `target/release/rivo`，对比 IDEA 2026.3.1（`IU-263.8311.190`）MCP Server。

### 3.1 跨库盲测套件（`.rivo-work/blind_audit.py --replay`）

| 仓库（请求数） | IDEA 总耗时 | Rivo 总耗时 | 总耗时加速 | IDEA p50 | Rivo p50 | p50 加速 | IDEA 峰值 RSS | Rivo 峰值 RSS | 内存降低 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **spring-petclinic**（67） | 17,705.4 ms | 1,704.7 ms | **10.4x** | 313.43 ms | 20.45 ms | **15.3x** | 3,642.2 MB | 77.8 MB | **46.8x** |
| **RuoYi**（85） | 24,584.6 ms | 8,965.9 ms | **2.7x** | 309.94 ms | 23.84 ms | **13.0x** | 3,754.9 MB | 128.8 MB | **29.2x** |
| **commons-lang**（210） | 61,598.4 ms | 9,314.5 ms | **6.6x** | 313.68 ms | 7.09 ms | **44.2x** | 3,505.7 MB | 193.2 MB | **18.1x** |

### 3.2 真实工程全工具回归套件（`.rivo-work/realworld_compare.py --replay`）

| 仓库（请求数） | IDEA 总耗时 | Rivo 总耗时 | 总耗时加速 | IDEA p50 | Rivo p50 | Rivo 启动 | IDEA 峰值 RSS | Rivo 峰值 RSS | 内存降低 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **spring-petclinic**（82） | 28,420.0 ms | 5,276.8 ms | **5.4x** | 44.72 ms | 12.03 ms | 6 ms | 4,643.7 MB | 177.1 MB | **26.2x** |
| **RuoYi**（74） | 23,459.0 ms | 9,719.5 ms | **2.4x** | 45.00 ms | 21.71 ms | 2 ms | 4,023.0 MB | 132.0 MB | **30.5x** |
| **mybatis-3**（67） | 24,196.5 ms | 6,002.0 ms | **4.0x** | 76.11 ms | 9.92 ms | 2 ms | 3,321.6 MB | 174.6 MB | **19.0x** |

---

## 4. 逆向 IDEA 2026.3.1 与验证工具链说明

本机已备好全部对比与逆向基础设施（均在 `.rivo-work/`，被 `.gitignore` 忽略，**切勿提交**）：

1. **IDEA 2026.3.1 安装目录与反编译方式**
   - 位置：`.rivo-work/idea-2026.3.1/IntelliJ IDEA.app/Contents`
   - 核心插件 JAR：`plugins/java/lib/**/*.jar`、`lib/**/*.jar`（注意 IDEA 2026.3 将大部分 Java 检查类放在 `lib/modules/` 与 `plugins/java/lib/modules/` 下，遍历需 `recursive=True`）。
   - 使用 IDEA 自带 **JBR 25 + Fernflower** 直接反编译任意 `.class`：
     ```bash
     ".rivo-work/idea-2026.3.1/IntelliJ IDEA.app/Contents/jbr/Contents/Home/bin/java" \
       -cp ".rivo-work/idea-2026.3.1/IntelliJ IDEA.app/Contents/plugins/java-decompiler/lib/java-decompiler.jar" \
       org.jetbrains.java.decompiler.main.decompiler.ConsoleDecompiler -dgs=1 <in_classes_dir> <out_src_dir>
     ```
   - **REA CLI** 已安装，需要 Node v24.24.0（`/Users/fall/.nvm/versions/node/v24.24.0/bin`），参考脚本见 `.rivo-work/rea_extract.py`。
   - **逆向工作流**：
     1. 先在真实仓库上对比定位具体差异（不要靠猜）。
     2. 用 REA / Fernflower 反编译 IDEA 2026.3.1 对应 inspection / PSI / doc / call-hierarchy 类（包括它调用的 `PsiUtil`、`ExpressionUtils`、`TypeConversionUtil`、`MethodCallUtils`、`JavaDocInfoGenerator`、`HtmlToMarkdown` 等底层工具类）。
     3. 确认 IDEA 的真实判定条件、默认配置项、语言级别门槛、抑制别名与边界行为，再在 Rivo 共享模块中用纯 Rust 重新表达（必要时重构 Rivo 的模块接口，而非叠补丁）。
     4. 为每个修正点补写正例 + 反例集成测试。

2. **对比脚本与快速回放**
   - 3 仓盲测快速回放（对比已录制的 IDEA 2026.3.1 基线，约 25s）：
     ```bash
     .rivo-work/venv/bin/python .rivo-work/blind_audit.py --replay
     ```
   - 3 仓全工具套件快速回放（约 25s）：
     ```bash
     .rivo-work/venv/bin/python .rivo-work/realworld_compare.py --replay
     ```
   - 写入/重构工具对比脚本：`.rivo-work/realworld_write_compare.py`。
   - 克隆新 GitHub 仓库建议使用 `gh repo clone <owner>/<repo> /Users/fall/workspace/projects/Java/<name> -- --depth 1`（直接 `git clone https://...` 偶发 LibreSSL `SSL_ERROR_SYSCALL`）。

3. **交付前必须全部通过的 4 项工作区门禁**
   ```bash
   export JAVA_HOME=/Users/fall/Library/Java/JavaVirtualMachines/ms-21.0.10/Contents/Home
   export RIVO_JAVA_HOME="$JAVA_HOME"
   export RIVO_TOOLS_JAVA_HOME="$JAVA_HOME"

   cargo fmt --all --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --locked
   cargo build --release --bin rivo --locked
   ```

---

## 5. 后续仍需攻克的部分（按优先级排列）

### P0：继续通过新未见大型开源 Java 仓库验证通用性（防过拟合）
- 从 GitHub 引入第 5 / 第 6 个全新大型开源 Java 仓库（例如 **`FasterXML/jackson-databind`**、**`google/guava`**、**`netty/netty`**），先用 IDEA 2026.3.1 录制盲测基线，再用 Rivo 跑盲测，暴露尚未对齐的底层引擎逻辑（类型推断、泛型替换、DFA 空值/常量分析、重载消歧、Javadoc/契约推断等），继续以“逆向 IDEA 根因逻辑 → 纯 Rust 重构表达”的方式闭环。

### P1：`get_file_problems` 剩余核心 Java 检查项对齐
当前 `commons-lang` 120 文件盲测仅剩 40 条 FN（0 FP），按根因分为：
1. **高价值核心 Java 检查（约 13 条，均应通过逆向 IDEA 对应类用 Rust 实现）**：
   - `RedundantSuppression`（5x，如 `ObjectUtils.java:62`、`SerializationUtils.java:215,297`、`StrBuilder.java:833`、`CharSequenceTranslator.java:103`）——需逆向 `RedundantSuppressInspectionBase`，在文件检查完成后反查 `@SuppressWarnings(...)` 是否实际命中了对应诊断。
   - `RedundantMethodOverrideInspection`（1x，`CallableBackgroundInitializer.java:112`：`Method 'getTypedException()' is identical to its super method`）——已在 `/tmp` 反编译过，可按 AST 规范等价对比实现。
   - `CloneCallsSuperCloneInspection`（1x，`StrTokenizer.java:457`：`Method 'clone()' does not call 'super.clone()'`）。
   - `ConstantValue` / `Bitwise` / `NegativeIntHexConstant`（2x，`Conversion.java:1199`：`Negative int hexadecimal constant in long context` & `'0xffffffff & src >> shift' can be replaced with 'src >> shift'`）。
   - `LambdaCanBeMethodReference` & `MethodRefCanBeReplacedWithQualifier`（2x，`RandomUtils.java:77`、`EnumUtils.java:335`）。
   - `MagicConstant`（1x，`Streams.java:144`：`Should be one of: Spliterator.ORDERED, ...`，来自 JDK `@MagicConstant` 外部注解）。
   - `SafeVarargs` / `HeapPollution`（1x，`StrBuilder.java:833`：`Possible heap pollution from parameterized vararg type`）。
   - `SameParameterValue`（1x，`SystemUtils.java:2244`）与 `IfCommonParts`（1x，`StrTokenizer.java:438`）。
   - 注：`StringEscapeUtils.java:64,87,96` 的 3 条 `Unnecessary 'toString()' call` 经反编译 `ExpressionUtils.isConversionToStringNecessary` 确认系 IDEA 2026.3.1 `if ("write".equals(length))` 缺少 `return true;` 的上游缺陷（去掉 `.toString()` 无法编译），是否对齐需谨慎评估，默认不建议复刻非法编译建议；但**合法的** `UnnecessaryToStringCall`（字符串拼接、`StringBuilder.append`、`PrintStream.println`、`String.format`、`slf4j.Logger`）仍值得完整移植。
2. **跨文件代码查重 `DuplicatedCode`（`commons-lang` 22x / `RuoYi` 2x）**：
   - 属 IDEA 独立子系统（基于 token/AST 指纹的跨方法/跨文件重复片段检测，WeakWarning）。如要补齐 Recall 到 >96%，需逆向 `DuplicatedCodeInspection` 的最小 token 阈值与规范化算法并在 Rust 中实现有界索引。
3. **IDEA Ultimate 专属框架插件检查（按产品定位决策）**：
   - `spring-petclinic` 的 11 条 FN 全为 JPA 数据源表/列检查（`Cannot resolve table/column`）；
   - `RuoYi` 的 45 条 FN 为 Spring MVC 视图路径解析（37x）与 Spring `@Autowired` 字段注入提示（8x）。
   - `mybatis-3` 全工具套件中 `get_file_problems`（2/12 exact）还包含部分尚未在 `mybatis-3` 上逐项对齐的检查与诊断排序差异，值得单独过一轮。

### P2：`get_symbol_info` 剩余 8 项实质差异收尾（`commons-lang` 52/60 → 接近 60/60）
主要集中于 4 类可通用的 IDEA `JavaDocInfoGenerator` / `HtmlToMarkdown` 逻辑：
1. **继承 Javadoc 优先级与列表渲染**（`#187 ThresholdCircuitBreaker`、`#188 UncheckedFutureImpl`、`#203 TypeLiteral.equals`）：
   - 多个接口/类形成继承链时，`Specified by:` / `From interface:` 的去重和优先顺序对齐 `PsiMethod.findSuperMethods()`；
   - HTML `<ul><li>` 列表转 Markdown `- ...` 渲染（当前 `Object.equals` 与 `UncheckedFuture.get` 中的 `<ul><li>` 未转为 Markdown 列表）。
2. **`{@link ...}` 方法重载解析与参数格式**（`#172 ComparableUtils#is`、`#204 IntStream#of(int[])` → `#of(int...)`）：
   - 省略参数列表的 `{@link #is}` 需补全已解析方法的参数 FQN；
   - 引用可变参数方法时，目标 URL 需保持声明侧 `...` 形式而非源码手写的 `[]`。
3. **全限定类型名保留**（`#162 CompareToBuilder` 中的 `java.util.function.Supplier`、`#189 LockingVisitors` 中的 `org.apache.commons.lang3.function.FailableSupplier`）：
   - 需逆向 `JavaDocInfoGenerator` 何时在链接文本中保留包前缀而非简名。
4. **`<pre>` 紧邻句号时的空格边界**（`#158 Validate.exclusiveBetween`）。

### P3：`analyze_calls`、搜索排序、工程元数据与写入工具对齐
- **`analyze_calls`**：
  - 修复 `commons-lang` `#161 AbstractSupplier.asThis`（缺失 4 个 `LockingVisitorsTest` 调用方，根因大概率是自引用泛型 Builder 链 `B extends LVBuilder<..., B>` 的静态工厂返回类型与链式调用解析）。
  - 检查 `spring-petclinic`（6/9）与 `RuoYi`（6/8）中的 `analyze_calls` 误差（如构造器/重载歧义提示与继承链展开）。
- **搜索工具（`search_file` / `search_symbol` / `search_text` / `search_regex`）**：
  - 当前全工具套件中大部分差异为 `item_order_differs` 或排除/范围规则差异（如 `search_file` 匹配权重、非源码文件范围、符号索引排序），需逆向 IDEA 对应搜索排序逻辑对齐。
- **工程元数据（`get_project_modules` / `get_project_dependencies`）与 `lint_files`**：
  - 对齐多模块 Maven 工程（如 `RuoYi`）的模块依赖树与 `lint_files` 输出细节。
- **写入/重构工具**：
  - 继续用 `.rivo-work/realworld_write_compare.py` 扩展对比 `rename_refactoring`、`format_code`、`replace_text_in_file` 等写入类工具在真实工程上的行为一致性。

### P4：Windows 跨平台适配（待办）
- 前期已完成 macOS 跨平台方案设计（见历史跨平台设计文档）与实现，后续按用户计划还需补齐 **Windows** 适配与 CI/实机验证（路径分隔符、进程管理、JDK/Maven/Gradle 探测、文件锁与符号链接处理）。

---

## 6. 提醒：删除本交接文档

接手完成后，请执行：
```bash
git rm HANDOFF.md
```
并继续下一轮基于 IDEA 2026.3.1 字节码逆向的根本逻辑对齐。
