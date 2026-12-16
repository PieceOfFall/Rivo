# Java 转 Kotlin

在受信工程中用 convert_java_to_kotlin 转换同一模块下的文件。需要可用的 Kotlin 编译器和完整项目 JDK。先用版本控制保存当前工作。转换完成后，目标路径使用 .kt，原 .java 被移除。如果目标文件名已存在，将尝试使用 1、2 等数字后缀。

```sh
rivo --profile development --root /path/to/app call convert_java_to_kotlin '{"file_paths":["src/demo/Legacy.java"]}'
```

响应中的 converted 给出路径对。errors 包含未能迁移的输入及原因。默认处理能够解析到目标声明的 Getter 和 Setter 使用，externalUsageFiles 在有改动时列出最多 50 个外部文件。指定 fix_external_usages 为 false 限制为选择的文件，生成普通 Kotlin 属性以保留常见的 JVM 访问器。请在迁移后编译完整工程并复查公开 API。

## 验证和边界

* 模块要求存在 Kotlin JVM 的声明。可识别 IDEA Kotlin facet、标准 Maven 插件和常见的 Gradle Kotlin/JVM 插件声明。动态插件、约定插件和部分版本目录别名可能需要手动确认。
* Rust 代码负责分析、生成、引用定位和事务写入。用 Java 与 Kotlin 语法树做结构检查，再把修改过的文件及能解析的源码依赖复制到临时目录，调用外部编译器。使用原工程的语言级别和本地输出、lib 等类路径。验证不会启动构建脚本或运行应用。没有缓存的外部依赖、代码生成和自定义插件可能让校验失败。
* 可处理常见的类、接口、枚举、简单属性、构造器、泛型、数组、条件、循环和异常处理。复杂控制流、匿名类、部分表达式、跨语言平台类型和注释位置仍有限制。转换的 Kotlin 选词和开放性可能与 IDEA 有差异。编译成功不能证明语义等价。
* 语法有误或不支持的输入会在 errors 中列出。绑定不明确、校验失败或并发修改时整批拒绝写入。方法引用等无法确定如何更新的用法需要先自行审核。
* 通过 [项目 JDK 8 指南](java8.md) 配置 RIVO_JAVA_HOME 和 RIVO_TOOLS_JAVA_HOME。执行 `cargo test -p rivo-engine --test kotlin conversion::` 复现真实文件迁移和运行验证。
