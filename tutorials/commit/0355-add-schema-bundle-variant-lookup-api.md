# 背景

前几片已经把 schema bundle 的顶层契约逐步收口成了几层明确 API：

- 顶层 key 常量
- variant/object 两组 shape 常量
- `SchemaBundle::shape(key)`
- `SchemaBundle::object_schema(key)`

但这里还有一个不对称点：object shape 已经有专门的消费入口，variant shape 却还只能走通用 `schema(key)` 再由调用方自己知道“这个 key 应该是 variant schema”。

这会让消费层继续保留一层隐式知识：

- `execution_event` 这条路要走通用 `schema(...)`
- 再自己按 `oneOf` 处理

这和前面一直在做的“把契约变成一等协议 API”并不完全一致。

# 主要目标

这次的目标是把 variant shape 也补成和 object shape 对称的消费 API：

- 在 `SchemaBundle` 上新增 `variant_schema(key)`
- `protocol` 测试改成用它验证 variant shape
- `cli` 的 top-level schema 可见性和 `execution_event` variant 测试也改成用它

这样以后对于 schema bundle 的消费者来说：

- object schema 走 `object_schema(...)`
- variant schema 走 `variant_schema(...)`

不再需要只有一边有专门入口、另一边靠通用 API + 人脑约定。

# 改动概览

本次改了两个源码文件：

- `crates/protocol/src/lib.rs`
- `crates/cli/src/main.rs`

并新增教程：

- `tutorials/commit/0355-add-schema-bundle-variant-lookup-api.md`

## `crates/protocol`

新增：

- `SchemaBundle::variant_schema(key)`

它的行为和 `object_schema(key)` 对称：

- 先检查 `SchemaBundle::shape(key)` 是否为 `VariantOneOf`
- 如果是，就返回对应 schema
- 如果不是，就返回 `None`

同时协议测试也同步升级：

- `schema_bundle_lookup_helpers_follow_top_level_contract()` 现在会显式检查 variant helper
- `schema_bundle_exposes_expected_top_level_schema_shapes()` 对 variant 分支改成直接走 `variant_schema(...)`
- `execution_event_schema_exposes_planning_and_tool_fields()` 也改成从 variant helper 读取 schema

## `crates/cli`

CLI 测试里凡是本质上在消费 variant shape 的地方，也同步改成走：

- `parsed_bundle.variant_schema("execution_event")`

此外，`schema_bundle_pretty_json_exposes_all_top_level_schema_objects()` 和
`schema_bundle_pretty_json_preserves_top_level_schema_shapes()` 也进一步收口：

- variant key 走 `variant_schema(...)`
- object key 走 `object_schema(...)`

这样 CLI 不只是“知道 shape 分类”，还真正按分类入口消费。

# 关键知识

## “知道 shape” 和 “按 shape 消费” 是两回事

前一阶段我们已经让代码知道：

- 哪些 key 属于 variant
- 哪些 key 属于 object

但如果消费层仍然统一调 `schema(key)`，那 shape contract 仍然只是“元信息”，不是“消费路径的一部分”。

只有当调用方真正开始走：

- `variant_schema(...)`
- `object_schema(...)`

两条对称路径时，shape contract 才真正从“说明信息”升级成“API 结构”。

## 对称 API 能减少隐藏特例

如果只有 object 一侧有 helper，那么 variant 一侧就永远会在调用方心里留下一个隐藏特例：

- “这个不是 object，所以我要另外处理一下”

随着代码面演进，这类“只有一个的特例”很容易重新散落到多个测试和消费点。给 variant 一侧也补 helper，本质上是在主动消除这种隐式分支。

# 补充知识

## 设计 API 时，辅助方法是否值得抽出来，关键看消费面会不会重复

很多 helper 抽不抽都行，但这里 `variant_schema(...)` 值得单独存在，因为：

- 它表达的是稳定的协议概念，不是临时语法糖
- `protocol` 自己要用
- `cli` 也要用
- 后面如果还有别的导出或守卫层，也很可能继续用

也就是说，这不是“为了少打一行代码”的 helper，而是“值得成为协议消费入口”的 helper。

## 顶层 schema 仍然都是 JSON object，这和 variant helper 不冲突

虽然 `execution_event` 走 `variant_schema(...)`，它在序列化后的最外层仍然是一个 JSON object，里面包含 `oneOf`。

所以：

- `variant_schema(...)` 说的是“语义上它是 variant schema”
- `.as_object()` 仍然可以用于读取最外层 JSON object

这两层并不矛盾，一个是协议分类，一个是 JSON 表示形式。

# 验证

本次至少应验证：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

# 未覆盖项

这次没有改：

- schema bundle 的顶层成员集合
- README 的文档表述
- `runtime / brains / session` 的行为逻辑

本片只是在 `protocol` 和 `cli` 两层，把 variant schema 的消费入口补齐成和 object schema 对称的 API。
