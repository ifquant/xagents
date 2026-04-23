# 0416 Focus Lookup Helper Test On Negative Paths

本次提交继续收 `crates/protocol` 的重复测试面，把 `schema_bundle_lookup_helpers_follow_top_level_contract` 收窄到只验证真正独立的负向路径。

## 为什么做这片

这条测试之前同时在做两类事：

1. 正向断言
   - variant entry 能拿到 `variant_schema_variants(...)`
   - object entry 能拿到 `object_schema_type(...)`
2. 负向断言
   - object entry 不应该走 variant helper
   - variant entry 不应该走 object helper
   - 缺失 key 不应该匹配到 contract entry

但其中第 1 类已经被另一条更强测试覆盖了：

- `schema_bundle_exposes_expected_top_level_schema_shapes`

那条测试逐项验证了真实导出的 shape：

- variant 必须暴露 `oneOf`
- object 必须保持 `type = object`

所以在 `lookup_helpers` 测试里继续保留正向循环，就变成了重复覆盖。

## 改了什么

从 [crates/protocol/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/protocol/src/lib.rs) 的
`schema_bundle_lookup_helpers_follow_top_level_contract` 中删除了两段正向循环：

- variant entry 的正向 helper 循环
- object entry 的正向 helper 循环

保留下来的断言只剩真正独立的边界检查：

- `planner_context_packet` 走 variant helper 应该返回 `None`
- `execution_event` 走 object helper 应该返回 `None`
- `missing_schema` 不应该在 contract 表里找到

## 结果

这片之后，这条测试职责更清晰：

- 它不再重复验证“正常情况下 shape 正确”
- 它只负责验证“helper 在错误路径上不会误命中”

这样 protocol 顶层测试的分工更明确：

- shape 测试负责正向形状
- lookup helper 测试负责负向边界

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

一条测试同时承担“正向主流程”和“负向边界”时，很容易变胖。  
如果正向主流程已经被更强的专项测试覆盖，把它从这条测试里删掉，通常会让测试职责更清楚、失败时更容易定位原因。
