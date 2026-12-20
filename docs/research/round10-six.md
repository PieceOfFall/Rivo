# 六项目 Java 对照

六个项目共 1,002 个主请求。另对每个检查文件调用一次 `lint_files`，保留 565 个带检查 ID 的响应。其他定向样例、扩大分页、重复请求与第二次启动的录制都在分母外单列。原有测试和基准保留。IDEA、JDK、地区、索引状态与[第十轮复核条件](round10.md)一致。

## 固定输入

| 输入目录和上游版本 | Java 源码、语言级别和依赖 | 文件 / 符号 / 调用 |
|---|---|---:|
| [jackson](https://github.com/FasterXML/jackson-databind/tree/b9f9caa8a70a604667a27472725bf513471400f6) | 578 个正式源码，17，2 个二进制库及其源码附件 | 120 / 60 / 30 |
| [guava](https://github.com/google/guava/tree/8868c096cfdabbe38170b6e395369c315cfb72a1) | 606 个正式源码，8，5 个二进制库和 4 个源码附件 | 120 / 60 / 30 |
| [commons](https://github.com/apache/commons-lang/tree/578572c9d3563645fc76b41e8aba68a58c9ea42c) | 264 个正式源码，397 个测试源码，2 个 Java 测试资源，8，22 个 TEST 库 | 120 / 60 / 30 |
| [mybatis](https://github.com/mybatis/mybatis-3/tree/f4813a516088d2ae3e6f2bd4ed9f699f1c16db51) | 393 个正式源码，11，1,025 个测试源码，17，拆分源码集，58 个库 | 120 / 60 / 30 |
| [ruoyi](https://github.com/yangzongzhuan/RuoYi/tree/48f8ea19f32c203bab1960d5bba008c42f4a4eb0) | 六模块 287 个源码，17，134 个模块依赖归档 | 40 / 30 / 15 |
| [petclinic](https://github.com/spring-projects/spring-petclinic/tree/3be767b4d6ebde5e331302c546d31a3e6884737c) | 30 个正式源码和 20 个测试源码，17，158 个库 | 45 / 23 / 9 |

每个目录包含独立的 IDEA 项目模型。前两项的版本模板、模块描述符和依赖顺序见[原始输入](round10.md)。Commons 的正式源码、测试源码和测试资源分别放到 src、test、resources。保留仅在测试类路径中的 commons-lang3-3.20.0.jar。MyBatis 保留生产模块与测试模块间的关联。若依保留模块级库，独立的同根项目库对照不替换主录制。PetClinic 同时抽取两个源码根的文件，跳过 package-info。请求生成时不读取任何服务响应。

在准备好以上目录后安装 tree-sitter 0.27.0 和 tree-sitter-java 0.23.5。运行[六项目脚本](../../benchmarks/strict_six.py)时，首个参数是六个目录的父目录。以下命令的本地输入和输出路径通过环境变量传递。

```sh
python benchmarks/strict_six.py "$CASES" --check-only --include-lint
python benchmarks/strict_six.py "$CASES" --prepare "$NEW_LISTS" --include-lint
python benchmarks/strict_six.py "$CASES" --bin target/release/rivo --include-lint --rounds 3
```

脚本在启动服务前核对全部主请求的 SHA-256。项目缺失或请求漂移会中止。它不下载项目，也不验证磁盘上未查询的源码、JAR 内容或 IDE 配置。第二条命令导出 12 份请求列表供 IDEA 录制。第三条命令检查 Rivo 的冷、热响应是否相同，以及是否有超时、截断、跳过分析和未预期的错误。可通过 `--compare-bin` 同时验证两个版本。脚本内的自比对通过不代表与 IDEA 一致。

## e1f3a52 完整响应

| 工程 | get_file_problems | get_symbol_info 首录 | analyze_calls | 另测 lint_files |
|---|---:|---:|---:|---:|
| Jackson Databind | 52/120 | 60/60 | 30/30 | 52/120 |
| Guava | 59/120 | 50/60 | 29/30 | 59/120 |
| Commons Lang | 85/120 | 56/60 | 30/30 | 85/120 |
| MyBatis | 94/120 | 43/60 | 30/30 | 94/120 |
| 若依 | 17/40 | 29/30 | 15/15 | 17/40 |
| PetClinic | 25/45 | 23/23 | 8/9 | 24/45 |
| 合计 | **332/565** | **261/293** | **142/144** | **331/565** |

三个工具合计 735/1,002。730 项返回相同的成功响应，另 5 项返回相同的错误。Commons 第 183、184、187、195 项和 MyBatis 第 204 项使用原始的项目内编号。Jackson 第一次 lint_files 在 IDEA 端超时，仍在分母内。文件检查按带重复次数的完整诊断匹配，1,494 条相同，121 条多报，783 条漏报。另有 23 个文件仅诊断顺序不同。

* 符号信息在首录与稳定复测间有 21 项缩进差异，Guava 4 项，MyBatis 17 项。稳定复测合计 282/293，剩余差异包括契约推断和快速文档链接。保留首录。
* 调用中 71 项出向全部吻合，入向 71/73。Guava 第 191 项与 PetClinic 第 75 项仍有 IDE 进程中的 JShell 临时编号差异。单独检查两侧编号的一一映射和全部其他字段后两项相同。主表仍计为不一致，详见[调用复核](round10-calls.md)。
* 新脚本生成的 12 份清单与原录制的全部 1,567 个请求逐一相同。单轮冷、热自比对的 12 组响应摘要全部吻合，保留相同的 5 个工具错误。更多检查的证据见[框架入口](round10-framework.md)与[数值检查](round10-numeric.md)。

## 后续同清单复测

| 版本 | 文件检查 | 符号首录 | 调用 | 三项合计 | 相同 / 多报 / 漏报诊断 | 另测 lint_files |
|---|---:|---:|---:|---:|---:|---:|
| e9b0638 | 342/565 | 261/293 | 142/144 | 745/1,002 | 1,494 / 49 / 783 | 341/565 |
| 75f2552 | 344/565 | 261/293 | 142/144 | 747/1,002 | 1,508 / 47 / 769 | 343/565 |
| 15bb16a | 346/565 | 261/293 | 142/144 | 749/1,002 | 1,595 / 47 / 682 | 344/565 |
| 4a21b89 | 349/565 | 261/293 | 142/144 | 752/1,002 | 1,696 / 47 / 581 | 347/565 |

e9b0638 减少若依 35 条、PetClinic 37 条误报。75f2552 增加 14 条匹配的若依注入告警，消除 PetClinic 剩余两条误报。文件检查中若依、PetClinic 分别为 19/40 和 35/45。两个版本均没有丢失此前一致的请求或诊断。其他四项工程分数和 5 次双方相同的错误保持不变。单独核对时 23 项仍只有诊断排序差异。

15bb16a 补全若依 [87 条运行时类冲突提示](round10-runtime.md)，文件检查达到 21/40，其余五项目基本清单的输出不变。六项目合计 744 次成功响应和 5 次错误响应完全一致，另有 25 次文件检查仅顺序不同。

4a21b89 补全 [101 条重复片段诊断](round10-duplicates.md)。Jackson、Guava、MyBatis 各多 1 份与首录完全一致的响应。6 个项目里 34 个文件只剩诊断顺序不同，仍按不一致计算。与 15bb16a 相比未丢失已匹配的响应或诊断。
