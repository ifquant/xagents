# 背景

前几片已经把 schema bundle 的顶层 contract 逐步提升成了 entry 视图：

- `SchemaBundleContractEntry`
- `SchemaBundle::entries()`
- `SchemaBundle::entry(key)`
- `SchemaBundle::entries_for_shape(shape)`

但还有一个没完全收口的地方：即便调用方已经拿到了 entry，它通常还是要再写一层：

- `entry.key`
- 再调 `schema(entry.key)` / `variant_schema(entry.key)` / `object_schema(entry.key)`

这意味着消费层虽然在遍历 contract entry，但实际取 schema 的时候，仍然要把 entry 降回 key 再访问。

# 主要目标

这次的目标是把“按 contract entry 取 schema”也补成正式 API：

- 新增 `schema_for_entry(entry)`
- 新增 `variant_schema_for_entry(entry)`
- 新增 `object_schema_for_entry(entry)`

然后让 `protocol` 和 `cli` 的 entry 视角测试都切到这些 accessor 上，彻底实现“从 entry 到 schema”的直接消费。

# 改动概览

本次改了两个源码文件：

- `crates/protocol/src/lib.rs`
- `crates/cli/src/main.rs`

并新增教程：

- `tutorials/commit/0361-add-schema-bundle-entry-schema-accessors.md`

## `crates/protocol`

新增三个 entry-based accessor：

1. `schema_for_entry(entry)`
2. `variant_schema_for_entry(entry)`
3. `object_schema_for_entry(entry)`

它们的职责分别是：

- 任意顶层 schema 条目都能取 schema
- variant entry 只能取 variant schema
- object entry 只能取 object schema

其中后两者会同时利用 entry 自带的 `shape` 信息，避免调用方自己再决定该走哪条路径。

协议测试也同步对齐：

- `schema_bundle_contains_all_exported_schemas()` 改成按 `schema_for_entry(...)`
- `schema_bundle_lookup_helpers_follow_top_level_contract()` 里的全量 contract 访问改成按 `schema_for_entry(...)`
- `schema_bundle_exposes_expected_top_level_schema_shapes()` 在 variant/object 分支里也改成按 entry accessor 取 schema

## `crates/cli`

CLI 这边两个核心 top-level 契约测试也同步升级：

- `schema_bundle_pretty_json_exposes_all_top_level_schema_objects()`
- `schema_bundle_pretty_json_preserves_top_level_schema_shapes()`

它们现在都不再把 entry 降回 key，再手动决定调用哪个 accessor，而是直接用：

- `variant_schema_for_entry(entry)`
- `object_schema_for_entry(entry)`

这让 `cli` 侧真正进入了“entry-first”消费模式。

# 关键知识

## entry 视图如果不能直接取数据，就还不算完整消费入口

很多时候代码会停在“已经有 entry struct 了”，但如果调用方拿到 entry 后仍然得自己拆字段、拼调用，那么 entry 只是一个中间载体，不是完整入口。

把 `schema_for_entry(...)` 这一层补上，才意味着：

- contract entry 不只是描述信息
- 它已经能直接驱动后续数据访问

这是一种很关键的抽象成熟度提升。

## entry accessor 能减少“先分流再调用”的样板代码

像这次 `cli` 里的 top-level shape 测试，如果没有 entry accessor，典型写法就是：

1. `match entry.shape`
2. variant 分支调 `variant_schema(entry.key)`
3. object 分支调 `object_schema(entry.key)`

有了 entry accessor 之后，调用意图会更清楚：

- “我手里有一个 variant entry，请给我它的 variant schema”

这比“我有个 key，但我记得它来自某个 entry”要更一致。

# 补充知识

## accessor 的价值在于把已有约束变成接口边界

这里新增的不是全新能力，而是把已有约束正式变成接口：

- 某个 entry 是 variant
- 某个 entry 是 object

之前这是靠调用方遵守；现在它变成了 `variant_schema_for_entry(...)` / `object_schema_for_entry(...)` 这层 API 边界。

这种变化虽然看起来小，但会明显减少调用方重复写防御逻辑的需要。

## “entry -> schema” 这层打通后，后面更容易继续补高层元信息

一旦协议层已经支持：

- entry 枚举
- entry 查找
- entry 分组
- entry 取 schema

后面如果真的要继续加诸如：

- 文档 section
- 展示标签
- 稳定性等级

这些更高层元信息，消费侧就更容易直接围绕 entry 运作，而不用重新退回 key-based 视角。

# 验证

本次至少应验证：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

# 未覆盖项

这次没有改：

- README 文案本身
- schema bundle 的实际导出结构
- `runtime / brains / session` 的行为逻辑

本片主要是在 `protocol` 和 `cli` 两层，把 contract entry 到 schema 的访问链条继续补完整。
