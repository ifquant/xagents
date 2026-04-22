# 0381: 把 entry 作用域的 schema 访问收回到 `SchemaBundleContractEntry`

这次继续沿着 typed schema contract 做收口。

前面几轮已经把：

- key lookup 收回到 `SchemaBundleKey`
- shape 分组 lookup 收回到 `SchemaBundleShape`

但真正读取 schema 时，主路径还停留在：

- `bundle.schema_for_entry(entry)`
- `bundle.object_schema_properties_for_entry(entry)`
- `bundle.variant_schema_properties_for_entry(entry, "...")`

这说明 entry 虽然已经是一等 contract 对象，但“entry 如何从 bundle 里读到自己的 schema”这件事还没回到 entry 自己。

## 这次改了什么

在 [crates/protocol/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/protocol/src/lib.rs) 上给 `SchemaBundleContractEntry` 增加了一组方法：

- `key_str()`
- `schema(bundle)`
- `schema_object(bundle)`
- `variant_schema(bundle)`
- `variant_schema_variants(bundle)`
- `variant_schema_properties(bundle, variant_name)`
- `object_schema(bundle)`
- `object_schema_properties(bundle)`
- `object_schema_type(bundle)`
- `object_schema_definition(bundle, definition)`
- `object_schema_definition_properties(bundle, definition)`
- `object_schema_definition_enum_values(bundle, definition)`

然后把 `protocol` 和 `cli` 的主调用面都切过去。

## 为什么这片是自然下一步

如果 contract 主语要彻底对齐，那么三层应该是：

- `SchemaBundleKey` 负责定位 entry
- `SchemaBundleShape` 负责分组 entry
- `SchemaBundleContractEntry` 负责从 bundle 里读自己的 schema

也就是说，`SchemaBundle` 应该更像“数据容器”，而不是所有 entry-scoped 读取逻辑的长期宿主。

## 这片之后调用语义更顺了

现在测试和守卫会直接写成：

- `entry.schema(&bundle)`
- `entry.schema_object(&bundle)`
- `entry.object_schema_properties(&bundle)`
- `entry.variant_schema_properties(&bundle, "TaskQueueRecorded")`

这比原来那种 “bundle 作为主语 + for_entry 后缀” 更接近实际语义。

## 影响范围

这片只改了：

1. `protocol` 里的 contract / schema 测试
2. `cli` 里的 pretty-json / README 守卫

没有改 runtime、brains、session，也没有改 README 文案本身。

## 这片的价值

这不是新增功能，而是 contract API 层级的继续对齐。做完之后，schema contract 的三个 typed 主语就都各自承担了更自然的职责，不再依赖 `bundle.*_for_entry(...)` 这种过渡形态。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
