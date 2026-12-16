# 从 Spring 入口追踪调用

开启增强模式后可在只读工程中使用以下命令。示例基于若依的 Spring Boot 2 与 JDK 8 分支。分析不会启动 Spring、业务进程或数据库。

```sh
rivo --root /path/to/RuoYi --enhanced call find_spring_beans \
  '{"type":"com.ruoyi.system.service.ISysUserService"}'
rivo --root /path/to/RuoYi --enhanced call trace_http_endpoint \
  '{"httpMethod":"GET","path":"/system/user/list"}'
```

## 组件与注入

find_spring_beans 支持 name、type、offset、limit。类型可以是接口全名。先核对 symbol、filePath 和 line，再查看 dependencies。reason 说明候选筛选依据。status 为 ambiguous 或 unresolved 时没有选中的目标。集合注入保留多个候选。静态扫描保留条件及 profile 元数据，不启动容器，不能判断运行时条件、动态代理和编程式注册。

## HTTP 路由

不带路径或符号筛选时默认仅列路由。传 path、symbolFqn 或指定 depth 后可查看处理方法到源码调用、接口实现、出站 Feign 客户端和 SQL 模板的链路。depth 为 0 时只列路由。可通过 limit、offset、maxNodes 和 maxSqlChars 约束结果，也可传 includeSql 为 false。

当 GET /system/user/list 同时匹配固定路径及 /system/user/{userId} 时，优先保留固定路径。lessSpecificMatches 记录被排除的候选数。多个同等优先级的路径都会返回。没有模拟完整的 Spring Web 请求分派，复杂正则、表达式、配置占位符、请求头与媒体类型条件仍须在运行时核实。

calls 中的 call 来自源代码绑定，injection 表示匹配到注入点，implementation 表示可能的实现。clients 中的远程接口没有被调用。SQL 通过 Mapper 的全限定名和方法名关联。局部 include 会展开，条件标签和占位符保留原文。若依的两个固定版本均可追踪到 ruoyi-system/src/main/resources/mapper/system/SysUserMapper.xml 第 60 行。检查 truncated 及 warnings 确认是否达到查询上限。

## Spring Cloud Gateway

增强工具 `trace_gateway_route` 从 application 和 bootstrap 的 YAML、Properties 以及已识别的本地配置导入中查找声明式路由。支持 spring.cloud.gateway.routes、mvc.routes、server.webmvc.routes 和 server.webflux.routes。profile 可指定活动配置。示例使用另加了 edge 测试模块的若依副本，服务名为 portal。

```sh
rivo --root /path/to/cloud --enhanced call trace_gateway_route \
  '{"path":"/v1/system/user/list","httpMethod":"GET","gatewayModule":"edge","includeAdvice":true}'
rivo --root /path/to/cloud --enhanced call trace_gateway_route \
  '{"routeId":"admin","profile":"dev","limit":20}'
```

省略 path 时列出路由。提供具体路径后，工具核对 Path、Method 与 Host，按 order 排列候选，报告过滤器顺序和每次路径变化。StripPrefix、PrefixPath、SetPath、RewritePath 支持常用静态参数和路径变量。默认过滤器和路由过滤器按位置合并，重复 PrefixPath 保留跳过记录。输入的查询参数和片段不参与路径追踪，不返回请求头值和目标 URL。

lb 目标通过 spring.application.name 与本地模块关联。服务名唯一时，依次处理上下文和 Servlet 路径或 WebFlux 基础路径，再在该模块内比较控制器映射。handlers 复用 HTTP 调用树、Advice 及 MyBatis SQL。depth、maxNodes、includeSql、maxSqlChars 和 includeAdvice 的用法与 HTTP 路由相同。使用 gatewayModule、routeId、offset、limit 缩小结果。

status 为 conditional 时有未判定条件或过滤器。resolution 为 ambiguousService 时存在同名服务，unknownPath 表示无法确认下游路径。服务注册中心、外部配置中心、Java DSL、定制谓词和过滤器、环境变量与完整的 Java 正则方言可能改变执行结果。服务追踪不发起请求。

## SQL 与表的双向查询

```sh
rivo --root /path/to/RuoYi --enhanced call trace_sql \
  '{"symbolFqn":"com.ruoyi.web.controller.system.SysUserController.list(SysUser)"}'
rivo --root /path/to/RuoYi --enhanced call trace_sql \
  '{"table":"sys_user","includeEndpoints":true,"limit":5}'
```

可以同时指定 symbolFqn 与 table。起点是方法时沿调用链查找，起点是接口或类时会包含直接声明的查询。表名按全名或未限定名精确匹配，忽略大小写。可用 offset、limit 翻页。maxSqlChars 只收窄展示文本，单条语句至多分析 64000 字符。includeEndpoints 默认关闭，开启时反向查找八层内的 HTTP 入口。

tables 排除解析到的公共表表达式别名。JPQL 实体名单列在 entities。boundParameters、substitutions 与 conditions 分别列出绑定参数、原始文本替换和条件。不会求值、展开循环或连接数据库。analysis 为 parsed 表示静态语法树，template 表示处理了模板标签，partial 表示有未解析片段、动态替换、语法不完整或输入过长。此时表名可能来自词法分析，需要核对原文及运行时分支。

## 实体、列和仓库

```sh
rivo --root /path/to/spring-petclinic --enhanced call find_persistence_mappings \
  '{"entity":"Owner"}'
rivo --root /path/to/spring-petclinic --enhanced call find_persistence_mappings \
  '{"column":"owner_id"}'
rivo --root /path/to/spring-petclinic --enhanced call trace_sql '{"table":"types"}'
```

find_persistence_mappings 可按 entity、table、column 筛选或用 limit、offset 翻页。entity 支持源码类全名、短名和 JPA 的实体别名。支持 javax.persistence 和 jakarta.persistence 的字段及 JavaBeans 属性访问、映射父类、主键、显式关联和 MyBatis-Plus 的 TableName、TableId、TableField。列筛选包括显式 JoinColumn。遇到需要运行时命名策略的列或表，物理名称留空。trace_sql 只在名称唯一且有明确表名时将 JPQL 实体关联到表。

repositories 列出有源码泛型证据的仓库，derivedQueries 记录常见 Spring Data 方法名中的条件、组合、大小写和排序。请核对 unresolved，尤其是嵌套属性、复合键、命名查询和自定义仓库实现。实际 SQL 仍由运行时持久化提供方生成。暂未展开 orm.xml、复杂继承表策略和嵌入对象的覆盖映射。

## 配置来源和使用位置

```sh
rivo --root /path/to/RuoYi --enhanced call trace_spring_config \
  '{"key":"user.password.max-retry-count"}'
rivo --root /path/to/RuoYi --enhanced call trace_spring_config \
  '{"symbolFqn":"RuoYiConfig"}'
rivo --root /path/to/spring-petclinic --enhanced call trace_spring_config \
  '{"prefix":"spring.datasource","profile":"postgres"}'
```

按 key 精确查询，或按 prefix 查看子树。查询会统一连字符、下划线和大小写，保留点分层级与数组下标。symbolFqn 筛选使用配置的类、字段或方法。limit、offset 控制翻页。文件或文档带激活条件时，可传逗号分隔的 profile 对照各个定义的 active 标记。复杂表达式、未指定环境以及运行期自定义加载标为未知。此查询没有模拟 Spring 的属性源优先级或动态求值。

扫描 application、bootstrap 的 YAML 和 Properties 及其环境变体。对 @PropertySource 和 spring.config.import 只检查本工程内可见的 classpath 资源，不打开外部 URL。YAML 别名不展开，无法解析的文件列在 warnings。@Value、@ConditionalOnProperty、@ConfigurationProperties 的字段、实例 setter 和部分嵌套绑定会标为引用。占位符只列键名及有无默认值。命令不读取进程环境变量，不返回配置值和默认值。unresolved 表示未查到本地定义，仍可能来自外部配置中心、运行参数或环境变量。

## 切面、方法策略与代理边界

```sh
rivo --root /path/to/RuoYi --enhanced call trace_http_endpoint \
  '{"httpMethod":"GET","path":"/system/user/list","includeAdvice":true}'
rivo --root /path/to/RuoYi --enhanced call trace_spring_advice \
  '{"symbolFqn":"com.ruoyi.system.service.impl.SysUserServiceImpl.selectUserList(SysUser)"}'
rivo --root /path/to/RuoYi --enhanced call trace_spring_advice \
  '{"adviceFqn":"com.ruoyi.framework.aspectj.DataScopeAspect.doBefore(JoinPoint,DataScope)"}'
```

symbolFqn 可以是方法签名或类名。adviceFqn 可单独指定，以通知为起点反查候选目标。通过 limit、offset 分页。advice 记录常见的 @annotation、@within、within、execution、简单布尔组合及同一切面内的无参命名切点。支持按通知参数类型解析注解绑定。order 是源码给出的顺序值，不推断完整的拦截顺序。policies 标出方法或类声明的事务、权限、缓存等策略及位置，当前同类策略优先选方法级声明。

Spring 代理是否创建和实际分派取决于运行环境。proxyLimitations 标注 private、final 等限制，selfInvocations 列出可能绕过代理的同类直接调用。动态参数、外部切点、复杂 AspectJ 语法和无法展开的表达式单列在 unsupported。HTTP 追踪的 includeAdvice 默认关闭，开启后查看 interceptors 和 unsupportedAdvice。

## Spring Boot 自动配置

在增强模式里用 `trace_spring_autoconfiguration` 查看候选的注册位置、排除来源、静态条件、before、after 和 order。只读取工程和已识别的本地库，不运行 Wrapper、Java、SpEL 或配置表达式。

```sh
rivo --root /path/to/app --enhanced call trace_spring_autoconfiguration \
  '{"application":"com.ruoyi.RuoYiApplication","className":"DataSourceAutoConfiguration"}'
rivo --root /path/to/app --enhanced call trace_spring_autoconfiguration \
  '{"requiresClass":"javax.sql.DataSource","limit":20}'
rivo --root /path/to/app --enhanced call trace_spring_autoconfiguration \
  '{"profile":"prod","property":"db.enabled","includeLibraries":false}'
```

支持 JDK 8 项目使用的 spring.factories、AutoConfiguration.imports、AutoConfiguration.replacements、spring-autoconfigure-metadata.properties 和直接声明的 @ImportAutoConfiguration。类名可按短名或完整限定名筛选。多入口工程请用 application 指定启动类全名。未指定时，多入口的注解排除和导入会跳过并返回警告。可将 origins 中的 filePath 传入 read_file 的 file_path。续行的属性定位到属性起始行。

| decision | 含义 |
| --- | --- |
| candidate | 在已检查的条件中没有发现阻碍，仍可能有其他运行时条件 |
| excluded | 启动类注解、显式导入排除或配置中发现排除声明 |
| conditionsNotMet | 找到了不满足的静态条件，如属性明确不匹配或需要缺失的类已经存在 |
| unknown | 缺少依赖、条件依赖运行环境、存在多个定义或不能静态判断 |

属性判断只检查本地文件，配置值、表达式与 havingValue 均不返回。可选 profile 用逗号分隔。未声明的开关带 matchIfMissing 时会标记 matchedByDefault。缺失的类不会直接推断为运行时不存在。Bean 条件给出候选位置，保留运行时不确定性。分页以 limit、offset 控制，默认 50，最多 200。

结果涵盖识别到的模块和依赖。仅有二进制的 JAR 只读取其发布的元数据。未解析的传递依赖、独立测试资源、外部环境覆盖、动态导入、方法级条件和各版本的实际装配顺序都可能改变最终结果。需要确认 Bean 是否真正创建时，请使用独立受信的容器测试。
