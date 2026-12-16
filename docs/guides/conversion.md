# Java 转 Kotlin

在受信工程中用 convert_java_to_kotlin 转换同一模块下的文件。需要可用的 Kotlin 编译器和完整项目 JDK。先用版本控制保存当前工作。转换完成后，目标路径使用 .kt，原 .java 被移除。如果目标文件名已存在，将尝试使用 1、2 等数字后缀。

```sh
rivo --profile development --root /path/to/app call convert_java_to_kotlin '{"file_paths":["src/demo/Legacy.java"]}'
```

响应中的 converted 给出路径对。errors 包含未能迁移的输入及原因。默认处理能够解析到目标声明的 Getter 和 Setter 使用，externalUsageFiles 在有改动时列出最多 50 个外部文件。指定 fix_external_usages 为 false 限制为选择的文件，生成普通 Kotlin 属性以保留常见的 JVM 访问器。请在迁移后编译完整工程并复查公开 API。

## 调用方和生成代码

`fix_external_usages` 控制是否允许修改本批以外的文件。两种选择都会检查可定位的直接调用方。外部 Kotlin 代码可能同时使用 Java 的 `g.getLevel()` 和 `g.level`。迁移为 Kotlin 属性后，显式调用需要改为属性访问。关闭外部修改时，如果原调用方无法编译，工具会报告文件和原因并保留所有原文件。

* 只有 getter 的私有字段在没有写入时可以生成 `val`。类内部仍要写入时，使用带 `private set` 的属性。简单数值上下界可保留为自定义 setter。存在其他直接写入时，保留原方法，避免这些写入也被新 setter 限制。
* 顶层类和方法会检查工程内的继承与重写。没有其他用途的纯静态工具类可以生成 `object`。存在 Java 构造或静态调用时保留相应 JVM 入口。工程外的子类、反射和运行时代理需要单独确认。
* 在无条件读取数组、访问字符串长度等情况下可以推断非空参数。仅在分支中使用或有显式空值处理的参数保留可空类型，避免改变未进入分支时的结果。

## 验证和边界

* 模块要求存在 Kotlin JVM 的声明。可识别 IDEA Kotlin facet、标准 Maven 插件和常见的 Gradle Kotlin/JVM 插件声明。动态插件、约定插件和部分版本目录别名可能需要手动确认。
* Rust 代码负责分析、生成、引用定位和事务写入。用 Java 与 Kotlin 语法树做结构检查，再把修改过的文件、直接引用所选顶层类型的源文件及能解析的源码依赖复制到临时目录，调用外部编译器。使用原工程的语言级别和本地输出、lib 等类路径。验证不会启动构建脚本或运行应用。没有缓存的外部依赖、代码生成和自定义插件可能让校验失败。
* 可处理常见的类、接口、枚举、简单属性、构造器、泛型、数组、条件、循环和异常处理。复杂控制流、匿名类、部分表达式、跨语言平台类型和注释位置仍有限制。转换的 Kotlin 选词和开放性可能与 IDEA 有差异。编译成功不能证明语义等价。
* 语法有误或不支持的输入会在 errors 中列出。绑定不明确、校验失败或并发修改时整批拒绝写入。方法引用等无法确定如何更新的用法需要先自行审核。
* 通过 [项目 JDK 8 指南](java8.md) 配置 RIVO_JAVA_HOME 和 RIVO_TOOLS_JAVA_HOME。还需设置 `RIVO_KOTLIN_HOME` 指向包含 `bin/kotlinc` 的目录。执行 `cargo test --locked -p rivo-engine --test kotlin -- conversion:: --test-threads 1` 复现真实文件迁移和运行验证。缺少 Kotlin 编译器或工具 JDK 时，依赖编译器的测试会提前返回。
