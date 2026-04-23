# 0390 return shape entry groups as slices

这次提交继续把 schema bundle contract 的 shape 分组逻辑往 typed 主路径收。

之前 `SchemaBundleShape::entries()` 的实现是：

- 先拿 `SchemaBundleContractEntry::all()`
- 再按 `entry.shape()` 做一次过滤

这个实现当然能工作，但它仍然带着明显的“过渡态”味道。因为这里的 shape 只有两类：

- `VariantOneOf`
- `Object`

而且当前顶层 contract 顺序已经稳定，第一项就是 `execution_event`，后面五项都是 object schema。既然如此，每次都从全表扫一遍再过滤，就没有必要了。

这次改动把 `SchemaBundleShape::entries()` 改成直接返回固定 slice：

- `VariantOneOf => &SCHEMA_BUNDLE_CONTRACT[..1]`
- `Object => &SCHEMA_BUNDLE_CONTRACT[1..]`

这样做的好处很直接：

1. shape 分组不再依赖运行时过滤
2. 调用方拿到的是明确的 entry group，而不是“一个临时过滤器”
3. contract 的层级更加清楚：顶层表负责顺序，shape 负责切组

同步改动里：

- protocol 侧把 `.entries().copied().collect()` 改成了直接 `.entries().to_vec()`
- cli 侧 README 守卫因为现在拿到的是 slice，所以补了 `.iter()`

这片没有改行为语义，只是把 shape 到 entry group 的桥接从“过滤全表”收口成“直接切片”。

## 验证

- `cargo fmt --check`
- `cargo test -p xagents-protocol --lib`
- `cargo test -p xagents-cli`
