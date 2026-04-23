# 0414 Prune Redundant Shape Contract Test

本次提交继续收 `crates/protocol` 里的重复 schema contract 测试，删除了 `schema_bundle_shape_contract_matches_top_level_keys`。

## 为什么删这条

这条测试原来验证的是两件事：

1. `SCHEMA_BUNDLE_CONTRACT` 里哪几个 entry 属于 variant
2. 哪几个 entry 属于 object

但当前仓库里已经有更强的真实 shape 守卫：

- `schema_bundle_lookup_helpers_follow_top_level_contract`
  它验证了 variant/object helper 在正向和负向路径上的实际行为
- `schema_bundle_exposes_expected_top_level_schema_shapes`
  它逐项检查导出的 schema 结果：
  - variant entry 必须暴露 `oneOf`
  - object entry 必须保持 `type = object`

相比之下，`schema_bundle_shape_contract_matches_top_level_keys` 只是对同一事实做了一次表内分组重述，没有新增行为覆盖。

## 改了什么

从 [crates/protocol/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/protocol/src/lib.rs) 删除：

```rust
schema_bundle_shape_contract_matches_top_level_keys
```

保留的 shape 覆盖集中在：

- helper 行为是否正确
- 最终导出的 schema shape 是否正确

这样测试更贴近“真实输出契约”，而不是停留在中间列表分组。

## 结果

这片之后，protocol 顶层 schema 测试又少了一条重复断言：

- 继续保留真实导出 shape 的检查
- 不再保留仅对 contract 表做一次静态分组重述的测试

这能让后续继续收口时更容易判断每条测试是否真的还在提供新的保护。

## 验证

运行：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 一个相关知识点

测试里常见的一种重复是：

- 一条测试验证“静态配置长什么样”
- 另一条测试已经验证“这个配置最终导出的真实行为长什么样”

如果后者覆盖面更强，前者往往就可以删掉。  
因为真正重要的是系统最后表现出来的契约，而不是中间那份静态分组本身。
