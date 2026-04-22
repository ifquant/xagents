# 背景

前几片已经把 schema bundle 的顶层契约拆成了几层可用 API：

- `top_level_keys()`
- `keys_for_shape(...)`
- `shape(key)`
- `variant_schema(...)` / `object_schema(...)`

这已经比最早的“到处手写字符串列表和 shape 特判”好很多了，但还有一个小问题：

- key 和 shape 仍然是分开取的

也就是说，调用方如果想按完整 contract 遍历，仍然要自己先拿 key，再调用 `shape(key)`，或者先拿某组 keys，再自己推断它们属于哪种契约分组。

这说明协议层虽然已经暴露了事实，但还没有完全暴露“按条目遍历 contract”的视图。

# 主要目标

这次的目标是把顶层 schema contract 进一步提升成“条目”视图：

- 新增 `SchemaBundleContractEntry`
- 新增 `SCHEMA_BUNDLE_CONTRACT`
- 新增 `SchemaBundle::entries()`

这样消费层不再只能“按 key 访问 contract”，也可以直接“按 entry 遍历 contract”。

# 改动概览

本次只改了一个源码文件：

- `crates/protocol/src/lib.rs`

并新增教程：

- `tutorials/commit/0358-add-schema-bundle-contract-entries.md`

## 新增 contract entry 结构

新增：

- `SchemaBundleContractEntry { key, shape }`

再用它定义：

- `SCHEMA_BUNDLE_CONTRACT`

它现在成为 schema bundle 顶层 contract 的完整条目数组。

## 新增 entry 访问入口

新增：

- `SchemaBundle::entries()`

有了这层之后，协议消费者可以直接遍历：

```rust
for entry in SchemaBundle::entries() {
    // entry.key
    // entry.shape
}
```

这比“拿 key 再查 shape”更直接，也更接近完整 contract 视图。

## 协议测试同步切到 entry 视角

这次没有大面积改 CLI，而是优先把 protocol 自己的若干 contract 测试切到 entry 视角：

- `schema_bundle_contains_all_exported_schemas()`
- `schema_bundle_lookup_helpers_follow_top_level_contract()`
- `schema_bundle_shape_contract_matches_top_level_keys()`
- `schema_bundle_exposes_expected_top_level_schema_shapes()`

其中 `schema_bundle_shape_contract_matches_top_level_keys()` 现在不仅验证：

- entry 列表能投影出 top-level keys
- entry 列表能投影出 variant keys
- entry 列表能投影出 object keys

还把“entry 视图”和已有 key-group accessor 做了显式对齐。

# 关键知识

## accessor 解决“查得到”，entry 解决“遍历得自然”

`top_level_keys()` / `keys_for_shape()` 解决的是：

- 我怎么拿到这组 key

`entries()` 解决的是：

- 我怎么按完整 contract 条目自然地遍历

这两层不是互相替代，而是互补关系。对于需要组合 `key + shape` 的场景，entry 视角更自然，也更少让调用方自己重新拼装事实。

## contract entry 是对协议的一种更高层建模

一旦协议里已经稳定存在：

- key
- shape

把它们打包成 entry 就是很自然的下一步。这样后面如果还要补别的顶层元信息，例如：

- 文档分组标签
- CLI 展示名称
- 是否属于稳定外部契约

也更容易继续在 entry 上扩展，而不是再新增一组平行常量。

# 补充知识

## 为什么这次先改 protocol，不急着大面积改 CLI

这片的重点是先把“更高层的 contract 视图”建立起来。只要协议层先稳定提供 entry 视图，后面的消费层再逐步切过去会更自然。

如果一开始就 protocol/cli/README 一起大改，容易把一个很清晰的协议收口片，做成过宽的横切改动。

## const 元数据数组是很适合做协议事实底座的

像 `SCHEMA_BUNDLE_CONTRACT` 这种静态元数据数组，优点是：

- 零运行时构造成本
- 顺序稳定
- 易于测试
- 易于被多个 helper 投影成不同视图

对于这种“成员少、结构稳定、需要强契约”的元数据，const 数组通常比动态构造更稳。

# 验证

本次至少应验证：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
```

# 未覆盖项

这次没有改：

- CLI / README 的文案或守卫逻辑
- schema bundle 的实际导出内容
- `runtime / brains / session` 的行为逻辑

本片主要是在 `protocol` 内部，把顶层 schema contract 再提升成条目级视图，为后续消费层继续收口打基础。
