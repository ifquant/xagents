# 背景

前一片已经把 variant schema 的消费入口补成了和 object schema 对称的 API：

- `variant_schema(key)`
- `object_schema(key)`

但 `execution_event` 这一类 variant schema 还有一层内部结构仍然在重复解析：

- `.get("oneOf")`
- `.and_then(as_array)`
- 遍历每个 variant
- 找 `properties`
- 找某个具体 variant 名
- 再下探到它的 `properties`

这段路径在 `crates/protocol` 和 `crates/cli` 两边都还在手写。也就是说，虽然顶层入口已经收口了，variant schema 的内部成员读取逻辑还没有真正收口。

# 主要目标

这次的目标是把 variant schema 的内部提取路径也提升成 protocol helper：

- 新增 `variant_schema_variants(key)`
- 新增 `variant_schema_properties(key, variant_name)`

然后让 `protocol` 和 `cli` 里的 `execution_event` schema 守卫都直接走这两个 helper，而不是继续手拆原始 JSON 路径。

# 改动概览

本次改了两个源码文件：

- `crates/protocol/src/lib.rs`
- `crates/cli/src/main.rs`

并新增教程：

- `tutorials/commit/0356-add-variant-schema-properties-helper.md`

## `crates/protocol`

新增两个 helper：

1. `variant_schema_variants(key) -> Option<&[Value]>`

负责返回某个 variant schema 顶层 `oneOf` 数组。

2. `variant_schema_properties(key, variant_name) -> Option<&Map<String, Value>>`

负责直接返回某个命名 variant 的 `properties` map。

这两个 helper 叠起来后，调用方就不用再关心原始 JSON 路径该怎么走。

协议测试也同步升级：

- `schema_bundle_lookup_helpers_follow_top_level_contract()` 现在会检查 `variant_schema_variants(...)`
- `schema_bundle_exposes_expected_top_level_schema_shapes()` 对 variant shape 改成只检查 helper 是否能取到 variants
- `execution_event_schema_exposes_planning_and_tool_fields()` 直接改成通过 `variant_schema_properties(...)` 验证关键 variant

## `crates/cli`

CLI 的 `schema_bundle_pretty_json_exposes_execution_event_variants()` 也同步切换：

- `execution_event oneOf variants` 改成从 `variant_schema_variants("execution_event")` 获取
- `CoordinatorObservationRecorded` / `TaskQueueRecorded` / `ToolCallCompleted` 的属性读取改成走 `variant_schema_properties(...)`

这样 CLI 不再维护一份自己版本的 variant-path JSON 导航逻辑。

# 关键知识

## 顶层 helper 收口之后，内部路径同样值得收口

很多代码重构只会把最外层入口统一掉，但忽略内部结构读取路径仍然被重复实现。这里就是一个典型例子：

- `variant_schema("execution_event")` 已经统一了入口
- 但进入 schema 之后如何找到某个 variant 的 `properties`，依旧是重复逻辑

如果不继续把这层也收口，调用方仍然会在细节层面各自维护 JSON 结构假设。长期看，这和“没收口干净”差不多。

## helper 的价值在于把协议结构变成可命名概念

`variant_schema_properties(key, variant_name)` 这个名字本身就在传达一层明确概念：

- “这个 schema 是 variant schema”
- “我要拿其中某个命名 variant 的 properties”

相比一长串 `.get(...).and_then(...)`，这种 helper 更接近“协议语言”，也更适合作为后续测试和守卫的复用入口。

# 补充知识

## `serde_json::Map<String, Value>` 适合承载 schema property map

这里 helper 返回的是：

- `&Map<String, Value>`

而不是重新定义一个自有结构。原因很简单：

- schema 导出本来就是动态 JSON
- 我们当前只需要稳定导航，不需要再给每层 schema 写一套 Rust 类型

所以保留 `serde_json::Map` 作为中间层，是一个足够稳又不过度建模的选择。

## 从测试里抽 helper，不等于“只服务测试”

虽然这次最直接的消费方是测试，但 helper 放在 `crates/protocol` 而不是 `crates/cli` 测试模块里，是因为它表达的是稳定协议结构，而不是某个测试专用技巧。

换句话说，这类 helper 虽然先在测试里证明价值，但它代表的是“协议消费 API”的继续成型。

# 验证

本次至少应验证：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

# 未覆盖项

这次没有改：

- schema bundle 的顶层 key / shape 分类
- README 文档表述
- `runtime / brains / session` 的行为逻辑

本片只是在 `protocol` 和 `cli` 两层，把 variant schema 的内部成员读取路径继续收口成可复用 helper。
