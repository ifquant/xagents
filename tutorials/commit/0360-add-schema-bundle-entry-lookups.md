# 背景

上一片已经把 schema bundle 的顶层协议提升成了 entry 视图：

- `SchemaBundleContractEntry`
- `SchemaBundle::entries()`

这让消费层终于可以直接遍历完整 contract，而不是只拿 key 再补 shape。

但还有两个小缺口：

1. 如果调用方想按 key 取某个 contract entry，还得自己在 `entries()` 上查找
2. 如果调用方想只看某种 shape 的 entries，还得自己 `filter(|entry| entry.shape == ...)`

也就是说，虽然 entry 视图已经存在，但最常见的两种 entry 访问方式还没有变成一等 API。

# 主要目标

这次的目标是把 entry 访问再补完整：

- 新增 `SchemaBundle::entry(key)`
- 新增 `SchemaBundle::entries_for_shape(shape)`

然后把 `protocol` 和 `cli` 里已有的 entry 过滤逻辑切到这两个 helper，减少继续手写 `.find(...)` / `.filter(...)`。

# 改动概览

本次改了两个源码文件：

- `crates/protocol/src/lib.rs`
- `crates/cli/src/main.rs`

并新增教程：

- `tutorials/commit/0360-add-schema-bundle-entry-lookups.md`

## `crates/protocol`

新增两个 helper：

1. `SchemaBundle::entry(key)`

按 key 返回对应的 contract entry。

2. `SchemaBundle::entries_for_shape(shape)`

按 shape 返回对应的 contract entries 迭代器。

随后协议层也同步吃这层 API：

- `shape(key)` 现在直接基于 `entry(key)`
- `schema_bundle_shape_contract_matches_top_level_keys()` 改成用 `entries_for_shape(...)` 收集 variant/object keys
- 同时新增对 `entry("execution_event")` / `entry("tool_call")` / `entry("missing_schema")` 的直接断言

这样协议层已经具备了三种层级清晰的访问方式：

- 全量遍历：`entries()`
- 单 key 查询：`entry(key)`
- 按 shape 分组：`entries_for_shape(shape)`

## `crates/cli`

CLI 这边先把 README 守卫里原本手写的 entry 过滤改成：

- `SchemaBundle::entries_for_shape(SchemaBundleShape::VariantOneOf)`
- `SchemaBundle::entries_for_shape(SchemaBundleShape::Object)`

这样 README 守卫已经不再自己关心 entry 该怎么筛选，只关心筛选后的条目该如何验证。

# 关键知识

## entry 视图存在后，查找和分组也应该成为正式入口

很多时候代码演进到 “有 entry 数组” 就停住了，但这通常还差一步。因为真实消费场景一般不止一种：

- 遍历全部条目
- 查询单个条目
- 查询某一类条目

如果后两种访问没有正式入口，调用方还是会继续自己写一层小逻辑，协议知识也就还没有完全收口。

## `entry()` 和 `entries_for_shape()` 是对不同访问模式的命名

这两个 helper 看起来都很小，但命名本身就很重要：

- `entry(key)` 说的是“按标识取协议条目”
- `entries_for_shape(shape)` 说的是“按分类取协议条目集合”

这种命名把调用方原本散落在 `.find(...)` / `.filter(...)` 里的意图，提升成了清晰的协议语言。

# 补充知识

## 迭代器返回值适合表达“按条件筛选的视图”

`entries_for_shape(shape)` 这里没有返回 `Vec`，而是返回一个迭代器视图。这样做的好处是：

- 不强迫分配
- 调用方可以直接 `.map(...)` / `.collect(...)`
- 更接近“这是一个筛选视图”，而不是一份新的独立数据

对于这种基于静态 contract 数组的派生访问，迭代器通常是比 `Vec` 更自然的表达。

## 小 helper 也能显著减少后续样板代码

像 README 守卫这种测试代码，逻辑本来就不复杂。但一旦这类模式在多处重复，哪怕只有一行 `.filter(...)`，长期看也会形成很多低价值样板。

这次把它们提成 helper，本质上是在给后续更多消费面提前铺路。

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

本片只是在 `protocol` 和 `cli` 两层，把 entry 视角下最常见的查询/分组方式补成正式 API。
