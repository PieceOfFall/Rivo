# 固定输入与验证范围

目标为 Linux x86_64 的 IntelliJ IDEA 2026.3.1 Ultimate，构建 IU-263.8311.190，自带 JBR 25.0.5.1+1-b635.102。项目 SDK 是 Temurin 21.0.13.1+2。启动条件为无界面、英文、美国地区、非内部模式，独立目录，等待项目导入和索引可用，通过本机 MCP 调用。SDK 由 jdk.table.xml 配置，使用 JRT 模块、源码包和 IDEA 的 JDK 注解。六项目源版本、源码根、依赖、语言级别见[工程表](../round10-six.md)。发行包散列及最初复核方法见[第十轮](../round10.md)。

## 首录实际覆盖

| 入口 | 请求 | 输入范围 | 首录不能证明的分支 |
|---|---:|---|---|
| get_file_problems | 565 | errorsOnly 为 false，超时 90,000 毫秒 | 只报错误、默认预算、越界文件和取消 |
| lint_files | 565 | 一次一文件，最低级别 warning，超时 90,000 毫秒 | 多文件竞争、重复、不同严重度、默认值、跳过与截断 |
| get_symbol_info | 293 | 文件、行和列 | 光标落在非符号、注入边界、文档根外和过期指针 |
| analyze_calls | 144 | 73 次来向，71 次去向，深度 1，每节点 20 个子项，超时 90,000 毫秒 | 其他方向或深度、页偏移、截断、循环、取消与恢复 |

Commons Lang 主清单第 183、184、187、195 项，MyBatis 第 204 项为错误响应，序号从 1 开始。Jackson 批量第 1 项的文件级 timedOut 为 true 且没有诊断，不能认定该文件没有问题。重复运行和定向实验独立记录，不覆盖这六个观测。

## 原始数据的摘要

每个数组按 UTF-8 编码，键排序，不加空白，不转义非 ASCII 字符。保留数组顺序，分别对 requests 和 results 求 SHA-256。每份结果保留 error 和 value，原来记录的错误、位置、缩进和顺序都不剔除。移除的是记录文件中不属于响应的机器路径、计时等元数据。摘要用于确认录制身份，不能代替对结果内容的复核。

| 工程与清单 | 项数 | 请求 SHA-256 | 首录结果 SHA-256 |
|---|---:|---|---|
| jackson · blind | 210 | `06efeddf9d717907f8c6d1ac8e0f3b7a2b5c1ec717b5c0b1da00dbd59b038ca6` | `bbc02b266e264de15a1359eda12c23a30a7052cef5342e1d303722934f438bde` |
| jackson · lint | 120 | `d0b37774f6adae3bb0ff23b73390c066c71a71724f76d4c2cf7ee2690d96cfc8` | `5dc582e596f1994ceca7aba22f0bef43f4f1a8972995ae9e56eb29d7bdef754f` |
| guava · blind | 210 | `20155a42175b6556e0ebdf0e2b264a7c06bf878cc5583f2398fc358222d76b11` | `04d07c7692d710e3936cb8df7c102f3c53a6bb442de168fe5f1f9c0e0a70118c` |
| guava · lint | 120 | `04603ceecfc81e0a122ab06c77c65de169c98cb594cdb7057c2a66535e4104b7` | `ab13fea3ae841d8b5330636a0149696ddc010510855c8d203b4ffe5acfd606cd` |
| commons · blind | 210 | `215521410ed1d65dfe7590aff367387a1089209eca93d6c17dc0e0dfdb0db492` | `cc7509e6e559fe35cae9b48e7396b6b6ff7cd5d3165888b60aff137caedf6967` |
| commons · lint | 120 | `86625d38ea6ed40ee9d6156fa0077d972900afbe9cf93646118d1a2f48aa2c14` | `069fdc4944962d04706c5b63e1100638f3acb2859adee6dcc4455614310d4ca2` |
| mybatis · blind | 210 | `b3adf5197e7f0aafa3406aef439d9f12176b0737016dff290909b0172bef7456` | `dfb06c737ac2ca8892da72b59b10db6cb59086cbe8c657010d4c97a2c501a6f9` |
| mybatis · lint | 120 | `370aba38bee0ef8ef4c6870e481fc30d49506ea4e76d959205d11e0f14a57b4e` | `73ac40c88b3927717d567e29cc881dfe0ea40f668828284650655e5238aa2e6e` |
| ruoyi · blind | 85 | `3dfa1f6664f46c784f49ca291249dbc82305f4b38011f96daf6ed4e543048acf` | `57b1865a2614cbbc94f3693d3f4506f00a381a777d9f3ffffc6e95a64c890ff4` |
| ruoyi · lint | 40 | `25e262880abcd6492a22e7484bca52a264dc4b69c45fa06e09e19e265a055cf9` | `b69175f624718fbfacf028623493ebe28319b7a2e7e61c1830e5886bb40cd5d4` |
| petclinic · blind | 77 | `dd92a52b67112148944338bcd04c243425b2f6fa0845d84eadf1d43127492e75` | `f5c6a29ade716331a0211af492880da117ff94b722647181acf3165357d1238b` |
| petclinic · lint | 45 | `f012297c0c79a605cc92d5048e3b41759dc6cc73f86a028c9c6347c3a8c68746` | `5493417290536127cdabaebaf2ee4be6cfd08aa69c7d5ea5c56d8bc4d1ae60a1` |

## 本地工程复核

按相对路径和文件 SHA-256 组成二元组数组，按相对路径排序后使用上面的 JSON 规则计算。模型计入 .idea 下的 XML 与全部 iml，归档计入工程内的 jar。按路径统计，硬链接和重复声明保留各自的路径。此表是复核时的本地状态，早期记录缺少逐文件时间点证明。原始工程、归档内容和反编译文件均留在本地。

| 工程 | 模型文件 | 模型 SHA-256 | 归档 | 归档清单 SHA-256 |
|---|---:|---|---:|---|
| jackson | 3 | `c4f355cad5eec45e5ee376a78371b7c0778910981307a09968fd45cdd2b2b615` | 4 | `e774a9c21d3b2389ee891efa0a1055033c3a2c23084bbe6cc6dd2fab758b92be` |
| guava | 3 | `6324bc756b21527596c32d817450d54c304c4187667a306770a080347eeb2263` | 9 | `b5d56d1b6c283910d78d1c05d6b837ab7d79dd013f7cf143fdbc5a0247f44ec7` |
| commons | 3 | `be669d35532cac78653e65216236960e418faaa162dcf40acea3654ca3752f1c` | 22 | `8f351a876c056a7b7d1e1dae9172dfdfbbadef68d1a5e2824733d78c0671094a` |
| mybatis | 4 | `87fe2a9c64cbcb0c645b200fd019364a5c68c6203cfeb8ecdf67c72791db6540` | 58 | `52727c83cfb85e26e91bfa8bcb4c7ac77edb21929f632bdb8327cda39fe9077c` |
| ruoyi | 8 | `3c9b09b1dd1ab345c2ff5167e09fcdf5af21b1a7fcd6a2276275b2758c250523` | 134 | `cbce389dce2456188421ccee9641bb382f27ae1409da9bf1b59f829b53469248` |
| petclinic | 3 | `27f5216f6941fe27a8b6f017778a06759d5438379eaed15658972f3f0baef4a6` | 158 | `b8ad1e292b6b290543f41d61a4dacf597a20de51ae6957f007172b7dc7db32b1` |
