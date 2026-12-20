# 同版注入配置的资源核对

IU-263.8311.190。对 [IntelliLang 的读取代码](injection-configuration.md)使用的 org.intellij.intelliLang.injectionConfig 声明和所指向的资源分别核对。表按发行包路径排列，不能用作扩展运行次序。SHA-256 截取自 JAR 中原始资源字节，方便在同一构建定位内容。未收录第三方配置全文。

## 核对方法

1. 从插件描述 XML 的 extensions 节点取对应扩展的 config 属性，保留描述文件所在归档，核对描述文件摘要。26 条声明包括多个重名资源。按各自完整资源路径在 lib、plugins 的 JAR 中取候选，按 Configuration.load 允许的根类型筛选。
2. 以归档路径和资源路径共同计数。24 条在声明本身的 JAR 中，另两条分别在 Groovy.jar 和 spring-security.jar，声明在同插件的 intellij.groovy.langInjection.jar 和 intellij.spring.security.intelliLang.jar 中。插件类加载器的 getResources、启用状态以及 URL 去重会决定实际加载情况。
3. 直接子节点中共 262 条 injection，按 injector-id 有 java 176、sql 37、js 20、xml 17、kotlin 7、groovy 5。下表“全部”计入所有支持，之后的计数只看小写 java。每个 Java 规则至少有一个 place。按首个构造调用和完整条件分别核对，410 个以 psiParameter 开始，68 个以 psiMethod 开始。禁用列是其中的子集。
4. 对全部 478 处位置按原始 XML 文本去重得到 475 个不同字符串。没有用声明文本代替匹配语义。模式的编译、受理与继承查找见[模式执行](injection-patterns.md)。

## 清单
| 配置所在 JAR | 资源 | SHA-256 前 12 位 | 全部 | Java | 参数 | 方法 | 禁用 | Java 目标及条数 |
|---|---|---|---:|---:|---:|---:|---:|---|
| intellij.database.sql.intelliLang.jar | META-INF/sqlInjections.xml | 08b31c68ec8b | 37 | 0 | 0 | 0 | 0 | — |
| Groovy.jar | resources/groovyInjections.xml | 4d1a0fad1eb7 | 6 | 1 | 6 | 0 | 0 | encoding-reference × 1 |
| intellij.javaee.jpa.ql.jar | JpaQLInjectionsJava.xml | 5b70ffd74ffc | 11 | 11 | 14 | 7 | 0 | HQL × 4、JPAQL × 7 |
| intellij.javaee.jpa.ql.jar | JpaQLInjectionsXml.xml | 2ba6817d5476 | 2 | 0 | 0 | 0 | 0 | — |
| intellij.javaee.jpa.ql.jar | SQLInjectionsJava.xml | ac33a3aa884b | 17 | 17 | 37 | 9 | 0 | SQL × 17 |
| intellij.javaee.langInjection.jar | xmlInjections.xml | b8d75bad108b | 2 | 0 | 0 | 0 | 0 | — |
| javaee-web.jar | javaInjections.xml | 517e37e95b81 | 2 | 2 | 2 | 0 | 0 | http-header-reference × 2 |
| intellij.kotlin.injection.jar | injection/kotlinInjections.k2.xml | f26949a91b89 | 2 | 0 | 0 | 0 | 0 | — |
| intellij.spring.core.injections.jar | javaInjections.xml | 5862bcdac1fb | 60 | 55 | 113 | 22 | 2 | SQL × 24、SpEL × 8、HQL × 5、JPAQL × 1、http-header-reference × 1、RegExp × 5、JSONPath × 3、JSON5 × 3、XML × 3、XPath × 1、Properties × 1 |
| intellij.spring.core.injections.jar | xmlInjections.xml | 797b26104ee8 | 2 | 0 | 0 | 0 | 0 | — |
| intellij.java.langInjection.jar | resources/assertJ.xml | 668ade42f620 | 6 | 6 | 14 | 0 | 0 | RegExp × 5、XML × 1 |
| intellij.java.langInjection.jar | resources/javaInjections.xml | 6fde67cf6d71 | 24 | 24 | 87 | 1 | 0 | Groovy × 1、XPath × 6、RegExp × 7、encoding-reference × 1、JSON × 4、JSONPath × 5 |
| intellij.javaFX.css.jar | javafxInjections.xml | 94e43d8d869c | 2 | 1 | 1 | 0 | 0 | CSS × 1 |
| javaee-jax-rs.jar | javaInjections.xml | adf255ed25a7 | 2 | 2 | 0 | 2 | 0 | http-header-reference × 2 |
| javaee-persistence-impl.jar | javaInjections.xml | dc926b263807 | 11 | 11 | 42 | 4 | 0 | SQL × 8、HTML × 1、JSON × 1、SparkSQL × 1 |
| javaee-persistence-impl.jar | rx-javaInjections.xml | 5bd22d7e7620 | 10 | 10 | 45 | 1 | 0 | SQL × 9、PostgreSQL × 1 |
| javaee-persistence-impl.jar | xmlInjections.xml | d2c148f4af4c | 4 | 0 | 0 | 0 | 0 | — |
| intellij.javascript.langInjection.jar | resources/jsInjections.xml | b279a957a85f | 20 | 0 | 0 | 0 | 0 | — |
| micronaut.jar | mnMongoDbJsonQueryInjections.xml | 599ce14a8a8b | 8 | 8 | 0 | 18 | 0 | Micronaut-MongoDB-JSON × 8 |
| intellij.micronaut.langInjection.jar | javaInjections.xml | 3e4193e578c1 | 2 | 2 | 1 | 1 | 0 | SQL × 1、RegExp × 1 |
| intellij.microservices.jvm.intelliLang.jar | com/intellij/microservices/jvm/javaInjections.xml | c20d6ce9ad75 | 20 | 20 | 41 | 0 | 0 | http-header-reference × 8、http-method-reference × 2、JSON × 2、XML × 2、JSONPath × 2、RegExp × 2、XPath × 2 |
| intellij.microservices.jvm.intelliLang.jar | com/intellij/microservices/jvm/javaJsonInjections.xml | 5b10d417b17a | 2 | 2 | 5 | 0 | 0 | JSON5 × 1、JSON × 1 |
| intellij.spring.boot.core.jar | javaInjections.xml | d454ef133d00 | 3 | 3 | 2 | 2 | 0 | spring-resource-reference × 1、Properties × 2 |
| spring-security.jar | resources/xmlInjections.xml | f10e6d4b0b34 | 1 | 0 | 0 | 0 | 0 | — |
| intellij.testng.langInjection.jar | javaInjections.xml | 2bb08025eb6f | 1 | 1 | 0 | 1 | 0 | RegExp × 1 |
| intellij.xml.langInjection.jar | resources/xmlInjections-html.xml | aff4c79ba40c | 5 | 0 | 0 | 0 | 0 | — |

## 可复核的边界

* 21 个目标 ID 中有引用注入器。上表各目标数量统计规则数，不按匹配位置展开。14 条显式写 single-file=false，所有 Java 规则都没有 value-pattern。因此仅靠这些资源无法触发[分文件分支](injection-operands.md)，该分支还要求非空值模式。JSONPath 三条及 XPath 一条带相同的忽略表达式，匹配百分号后跟小写 ASCII 字母。JavaFX CSS 一条同时提供前后缀。
* intellij.spring.core.injections.jar 内 javaInjections.xml 以 1 开始的第 16、17 个 injection 均指向 Spring JDBC SqlFunction 构造器的参数 1。显示名、属性和三个位置文本及顺序相同。构造器的前两个类型是 DataSource、String，另外两个签名依次增加 int 数组和 Class。第 16 条三个位置都启用，第 17 条禁用前两个。这解释了 3 个重复文本和 2 个禁用位置的全部差额。
* BaseInjection.equals 在 86、95 读取开关，因此这两条规则不相等。InjectionPlace.equals 只看模式，在位置表中却能相交。两条均作为本批待导入项且原有集合为空时，importInjections 的 placeMap 没有已有项，不会用本批第一条去合并第二条。已有同位置规则时则须按实际配置重走匹配。不能将 475 个不同文本当作 475 条生效规则。
* 有一条 SpEL 规则带两个 display-name 子节点。BaseInjection.loadState 直接调用 getChildTextTrim 取第一个，条目数仍按其外层 injection 计一。

Rust 对照 `76d1a4b` 的 `crates/java/src/resolve/injected.rs` 尚未见上述 IntelliLang 默认注入资源的加载。数量属于静态配置覆盖，没有推断任何一条实际参与某次请求。
