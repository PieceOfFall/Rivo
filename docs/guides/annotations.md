# 注解生成的 Java 成员

## Lombok

在增强模式按 Java 类或字段查询方法。工具读取源码和导入，不执行注解处理器。示例中的 model.Badge 带有类级 @Value、@Builder 和 @With。

```sh
rivo --root /path/to/project --enhanced call inspect_generated_members \
  '{"symbolFqn":"model.Badge.label","limit":20}'
rivo --root /path/to/project --enhanced call find_usages \
  '{"symbolFqn":"model.Badge.label"}'
```

members 中每项给出方法名、参数、返回类型、所属类、角色和字段坐标。builder 描述构建器的类名、工厂方法和终结方法。使用 nextOffset 继续翻页。find_usages 返回指向该字段的引用，其中可包括访问器、方法引用、with 方法和构建器调用。

支持 @Data、@Value、@Getter、@Setter、@With、类级 @Builder、@Accessors 的常用前缀与 fluent、chain 选项，考虑 AccessLevel.NONE 和部分手写方法。布尔字段 isOpen 对应 isOpen() 与 setOpen(boolean)。若改名为 ready，调用变为 isReady() 与 setReady(boolean)。改名预览会检查生成方法是否消失或撞名。处理重要工程时先审查 preview_refactoring 的差异，再运行项目的真实构建。

当前展示以字段为基础的方法。lombok.config 的级联、@SuperBuilder、@Singular、手写构建器、构造器级和工厂方法级 @Builder、编译器插件及所有泛型推断细节尚未完整建模。缺少生成结果时请检查导入、注解作用域和项目的编译设置。

## MapStruct

```sh
rivo --root /path/to/project --enhanced call trace_mapstruct \
  '{"symbolFqn":"model.ProfileMapper.view(Person)"}'
rivo --root /path/to/project --enhanced call trace_mapstruct \
  '{"symbolFqn":"model.Location.town"}'
```

可以按接口、映射方法、源或目标属性查找，也可省略 symbolFqn 分页查看全工程。items 中每一行代表一条对应关系。source 和 target 按路径拆分，每个 segment 保留声明和属性名。支持 @Mappings、重复 @Mapping、多个输入、@Context、@MappingTarget、JavaBean 属性、公开字段、部分 Lombok 成员和按同名属性自动匹配。rule 区分显式映射、隐式映射、忽略、常量和表达式。不求值或返回常量及表达式正文。

例如 person.address.town 对应方法参数、Person 的 address 和 Location 的 town 三处声明。find_usages 列出有确切文本范围的路径段，analyze_impact 可沿映射方法继续追踪到调用方。兼容模式 get_symbol_info 与增强模式可按 UTF-16 列从字符串路径定位声明。用于 Spring 时，区分普通 @Mapper 与带有 Spring componentModel 的映射器。

改名时只替换绑定到同一声明的路径段，并在预览后的内存快照复核绑定。只改隐式映射一侧可能丢失赋值，工具会报告冲突，先用 @Mapping 显式声明两侧。遇到 partial、partialMethods 或未解析路径，请人工核实。自定义访问策略、方法间配置继承、生成器参数、常量引用、集合映射、外部无源码类型、Kotlin 及某些构建器尚未完整建模。
