# 注入器的宿主选择

IU-263.8311.190。沿[项目服务](injection-lookup.md)的 calcInjectorMap 分析本地发行包的扩展描述符，再以同版类和 javap 复核返回类型。此表只回答哪些注入器进入按类筛选。注册顺序、是否已装入、索引模式、库、注解和文本限制，以及前项是否已产生结果，都能改变后续调用。

## 覆盖和读法

* 扫到 70 条 multiHostInjector 和 4 条 languageInjector 注册记录。KubernetesLanguageInjector 在同一来源的采集记录中出现两次。按实现全名去重后 73 项，其中 69 项多宿主，4 项旧式。所有项核对了声明的实现全名和字节码类名，不据此推断同时生效的实例数。
* 多宿主中 52 项从自身或父类的 elementsToInjectIn 直接读到类型常量，9 项从构造方法或静态字段追到初始化，8 项另走 UAST。表内括号是各自方法中读取 class 常量的偏移。直接返回一栏默认指 elementsToInjectIn。表的排列为描述符扫描顺序，order 列保留显式约束。描述符省略 .xml，通用 plugin 文件附插件目录名。
* TextMateHttpScriptInjector 有额外前提，发行服务存在且 isEmbeddedContentTypeExist 为假才在 26 返回 HttpScriptBody。否则 20 为空表。HtmlConditionalCommentInjector 虽声明 PsiComment，内部还要求 XmlComment。LanguageInjectionPerformerAdapter 列出所有 PsiElement，实际受语言扩展约束。JavaConcatenationToInjectorAdapter 列出字面量和模板片段，后续会重新计算操作数和锚点。
* 旧式四项通过 PsiManagerRegisteredInjectorsAdapter 接收 PsiLanguageInjectionHost。CLanguageInjector 内部先限 NativeDefinitionsCodeImpl。DockerFileShellScriptInjector 取 Shell Script 后按 DockerFileRunCommand 或 DockerFileHeredocContentBlock 分派。LiquibaseChangelogSqlInjector 和 MavenPluginConfigurationLanguageInjector 要求 XmlText，后者还查简单文本及文件语言。这些条件在普通 Java 字面量上均不成立。

## UAST 的两个请求类型

QLInjectorContext、PathVariableRegexInjector 的静态初始化在 9、14 取 UInjectionHost 和 UPolyadicExpression，17 调 UastFacade.getPossiblePsiSourceTypes。SpringDataFreeQLInjector 在原子惰性值的 lambda$static$0 用同样的两个类，18 调用。SpringDataQLInjectorBase 转到 QLInjectorContext。各自的 toList 才进入扩展宿主表。

UastFacade 按已装载语言插件依次收集返回的 ClassSet，以 ClassSetsWrapper 组合。toList 逐个展开再 concat。返回的 ClassSet 对插件变化有监听并重新构建内部集合。已有静态列表和动态 ClassSet 不能当作同一对象。

| 插件 | UInjectionHost | UPolyadicExpression |
|---|---|---|
| JavaUastLanguagePlugin | PsiElementMappingKt 静态初始化 2577、2586 为 PsiLiteralExpression | 3185、3195、3200、3205 为 PsiAssignmentExpression、PsiBinaryExpression、PsiPolyadicExpression |
| FirKotlinUastLanguagePlugin | KotlinPsiElementMappingKt 3059 开始含 KtAnnotatedExpression、KtBlockStringTemplateEntry、KtStringTemplateExpression、KtWhenConditionWithExpression | 3874 开始含前述四类和 KtBinaryExpression、KtWhenConditionInRange |
| GroovyUastPlugin | GroovyPsiElement | GroovyPsiElement |
| DeclarativeUastLanguagePlugin | DeclarativeElement | DeclarativeElement |

以上四个插件均有各自覆盖。UastLanguagePlugin 默认实现记录警告后返回 PsiElement，不能把默认实现套给 Java。SpringDataFreeQLInjector 声明上虽有 Java 宿主，其 getLanguagesToInject 仍要求 Ultimate 插件已禁用或找不到已安装插件。其他 SQL、路径和字符串注入器的实际生效条件需分别跟入。

## 逐类核对

| 实现 | 来源 | order | 类型读取位置 | 宿主 |
|---|---|---|---|---|
| LanguageInjectionPerformerAdapter | intellij.platform.analysis.impl | last | 直接返回 | PsiElement (0) |
| CrossFunctionSqlInjector | intellij.database.crossQueries | first | 直接返回 | SqlStringLiteralExpression (7)、SqlFunctionCallExpressionImpl (12)、SqlExpressionList (17) |
| CassFunctionBodyInjector | intellij.database.dialects.cassandra | — | 直接返回 | SqlStringLiteralExpressionImpl (0) |
| ExaScriptBodyInjector | intellij.database.dialects.exasol | — | 直接返回 | SqlInjectableRawInput (0) |
| GPlumFunctionBodyInjector | intellij.database.dialects.greenplum | — | FunctionBodyInjector.直接返回 | SqlStringLiteralExpressionImpl (0) |
| MongoJSInjector | intellij.database.dialects.mongo | — | 直接返回 | MongoJSLiteralExpressionImpl (0) |
| FunctionBodyInjector | intellij.database.dialects.postgresbase | — | 直接返回 | SqlStringLiteralExpressionImpl (0) |
| RsFunctionBodyInjector | intellij.database.dialects.redshift | — | FunctionBodyInjector.直接返回 | SqlStringLiteralExpressionImpl (0) |
| SFlakeFunctionBodyInjector | intellij.database.dialects.snowflake | — | 直接返回 | SqlStringLiteralExpressionImpl (0) |
| SqlParserSuggestionInjector | intellij.database.sql.core.impl | — | 静态初始化 | SqlStringLiteralExpression (0)、SqlInjectableRawInput (2) |
| SqlDtInjector | intellij.database.sql.core.impl | — | 直接返回 | SqlStringLiteralExpression (0) |
| SqlTypeBasedInjector | intellij.database.sql.intelliLang | — | SqlTypeBasedInjector$Holder.静态初始化 | SqlExpressionList (0)、SqlColumnDefinition (2)、SqlTypeCastExpression (4)、SqlSetAssignment (6)、SqlBinaryExpression (8) |
| GrConcatenation2InjectorAdapter | intellij.groovy.langInjection | last | 静态初始化 | GrLiteral (6)、GrStringContent (11) |
| GrConcatenationInjector | intellij.groovy.langInjection | — | 直接返回 | GrLiteral (0) |
| OrderByInXmlInjector | JPA/plugin | — | 直接返回 | XmlText (0) |
| K2KDocCodeBlockLanguageInjector | intellij.kotlin.injection | — | 构造 | KDocSection (17) |
| CLanguageInjector | intellij.kotlin.native | — | 旧式宿主 | PsiLanguageInjectionHost |
| SpringAopInjector | intellij.spring.aop | — | 直接返回 | XmlAttributeValue (0) |
| SpringContextSchemaInjector | intellij.spring.core.analysis.xml | — | 直接返回 | XmlAttributeValue (0) |
| SpringDataFreeQLInjector | intellij.spring.data.jpa.ql | — | SpringDataFreeQLInjector.lambda$static$0 | UAST 两类的映射 |
| SpringElInjector | intellij.spring.el | — | 直接返回 | XmlAttributeValue (6)、PsiLanguageInjectionHost (11) |
| Angular2Injector | intellij.angular.backend | after JSCommentInjector, before JSConfigurationInjector | 直接返回 | JSLiteralExpression (7)、XmlText (12) |
| DockerFileShellScriptInjector | intellij.clouds.docker.file | — | 旧式宿主 | PsiLanguageInjectionHost |
| KubernetesLanguageInjector | intellij.clouds.kubernetes.backend | — | 直接返回 | YAMLScalar (7) |
| CssLanguageInjector | intellij.css.common.psi | — | 直接返回 | XmlAttributeValue (6)、CssExpression (11) |
| JavaConcatenationToInjectorAdapter | META-INF/JavaPlugin | first | 静态初始化 | PsiLiteralExpression (0)、PsiFragment (2) |
| JavadocInjector | META-INF/JavaPlugin | — | 直接返回 | PsiSnippetDocTag (0) |
| JavaFormatInjector | intellij.java.langInjection | — | 直接返回 | PsiLiteralExpression (0) |
| ScriptLanguageInjector | intellij.javaFX | — | 直接返回 | XmlText (0) |
| JakartaDataQLInjector | javaee-jakarta-data/plugin | — | QLInjectorContext.静态初始化 | UAST 两类的映射 |
| RSPathVariableRegexInjector | javaee-jax-rs/plugin | — | PathVariableRegexInjector.静态初始化 | UAST 两类的映射 |
| JSInXmlLanguagesInjector | intellij.javascript.backend | — | 直接返回 | XmlText (6)、XmlAttributeValue (11) |
| JSLanguageInjector | intellij.javascript.backend | — | 直接返回 | JSDocComment (0) |
| DojoLanguageInjector | intellij.javascript.backend | — | 静态初始化 | XmlAttributeValue (0) |
| JSRegexpInjector | intellij.javascript.backend.regexp | — | 直接返回 | JSLiteralExpression (0) |
| JSCommentInjector | intellij.javascript.langInjection | after TemporaryPlacesInjector | JSInjectorBase.直接返回 | JSLiteralExpression (0) |
| JSConfigurationInjector | intellij.javascript.langInjection | after JSCommentInjector | JSInjectorBase.直接返回 | JSLiteralExpression (0) |
| JsonSchemaBasedLanguageInjector | intellij.json.backend | — | JsonSchemaInjectorBase.直接返回 | JsonStringLiteral (0) |
| JsonSchemaRegexInjector | intellij.json.backend.regexp | — | JsonSchemaInjectorBase.直接返回 | JsonStringLiteral (0) |
| LiquibaseChangelogSqlInjector | intellij.liquibase.core | — | 旧式宿主 | PsiLanguageInjectionHost |
| CodeFenceInjector | intellij.markdown.fenceInjection | — | 构造 | MarkdownCodeFence (5) |
| CodeFenceTemporaryLangInjector | intellij.markdown.fenceInjection | — | CodeFenceInjector.构造 | MarkdownCodeFence (5) |
| MavenPluginConfigurationLanguageInjector | intellij.maven | — | 旧式宿主 | PsiLanguageInjectionHost |
| MnPathVariableRegexInjector | micronaut/plugin | — | PathVariableRegexInjector.静态初始化 | UAST 两类的映射 |
| MicronautDataQLInjector | intellij.micronaut.data | — | QLInjectorContext.静态初始化 | UAST 两类的映射 |
| MnELInjector | intellij.micronaut.el | — | 直接返回 | XmlAttributeValue (6)、PsiLanguageInjectionHost (11) |
| HttpRequestBodyInjector | intellij.restClient.intelliLang | — | 静态初始化 | HttpRequestMessagesGroup (0) |
| HttpClientAwsAppSyncJsonToHeaderInjector | intellij.restClient.intelliLang | — | 直接返回 | HttpRequestTarget (0) |
| HttpClientRequestTargetJsonPathInjector | intellij.restClient.jsonPath | — | 直接返回 | HttpVariableBaseImpl (0) |
| TextMateHttpScriptInjector | intellij.httpClient.textMate.highlighting | — | 直接返回 | HttpScriptBody (26) |
| SpringCloudStreamSpringELInjector | intellij.spring.boot.cloud.stream.el | — | 直接返回 | PsiLanguageInjectionHost (0) |
| SpringBootApplicationPropertiesValueRegexInjector | intellij.spring.boot.core | — | 直接返回 | PropertyImpl (0) |
| SpringTestingConfigFileAttributeInjector | intellij.spring.boot.core | — | 直接返回 | PsiLiteralExpression (0) |
| SpringBootAutoconfigureSpringELInjector | intellij.spring.boot.el | — | 直接返回 | PsiLiteralExpression (0) |
| SpringDataMongoDBSpELInjector | intellij.spring.data.mongodb | — | QLInjectorContext.静态初始化 | UAST 两类的映射 |
| SpringDataQLInjector | intellij.spring.data.ql | — | QLInjectorContext.静态初始化 | UAST 两类的映射 |
| MVCRequestMappingRegexInjector | intellij.spring.mvc.impl | — | PathVariableRegexInjector.静态初始化 | UAST 两类的映射 |
| SpringJsInjector | intellij.spring.mvc.impl.jsp | — | 直接返回 | XmlAttributeValue (0) |
| SpringTaglibELInjector | intellij.spring.mvc.impl.jsp | — | 直接返回 | XmlAttributeValue (0) |
| SpringSecuritySpElAccessInjector | intellij.spring.security.el | — | 直接返回 | XmlAttributeValue (0) |
| SpringSecurityJspSpElAccessInjector | intellij.spring.security.jsp | — | 直接返回 | XmlAttributeValue (0) |
| SpringSecurityAopPointcutExpressionInjector | spring-security/plugin | — | 直接返回 | XmlAttributeValue (0) |
| StyledComponentsInjector | styled-components/plugin | — | 直接返回 | JSLiteralExpression (7)、XmlAttributeValue (12) |
| ThymeleafInlineScriptInjector | intellij.thymeleaf.javascript | — | 直接返回 | JSLiteralExpression (0) |
| ThymeleafExpressionsInjector | intellij.thymeleaf.paid | — | 直接返回 | XmlAttributeValue (6)、XmlText (11) |
| VueInjector | intellij.vuejs.backend | before JSConfigurationInjector, before PolySymbolsHtmlText, after TemporaryPlacesInjector | 直接返回 | XmlTextImpl (7)、XmlAttributeValueImpl (12)、JSLiteralExpressionImpl (17) |
| WebComponentsSelectorInjector | intellij.webcomponents.css.shared | — | 直接返回 | XmlAttributeValue (4) |
| XsdRegExpInjector | intellij.xml.analysis.impl | — | 直接返回 | XmlAttributeValue (0) |
| HtmlConditionalCommentInjector | intellij.xml.analysis.impl | — | 直接返回 | PsiComment (0) |
| HtmlSymbolsTextInjector | intellij.xml.analysis.impl | before JSConfigurationInjector, after TemporaryPlacesInjector | 直接返回 | XmlTextImpl (7)、XmlAttributeValue (12) |
| HtmlScriptLanguageInjector | intellij.xml.impl | — | 直接返回 | XmlText (0) |
| XmlLanguageInjector | intellij.xml.langInjection | — | 直接返回 | XmlTag (6)、XmlAttributeValue (11) |
| XPathLanguageInjector | xpath/plugin | — | 直接返回 | XmlAttributeValue (0) |
