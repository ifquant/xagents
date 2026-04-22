# 0363-add-object-schema-property-helpers

这次提交继续沿着 `SchemaBundle` contract helper 主线收口，但目标从“顶层 entry 和 schema 对象”进一步下探到了 object schema 的内部节点。

前面几轮已经做了这些事：

- 用 `SchemaBundleContractEntry` 表达顶层 contract
- 补 `schema_for_entry(...)`
- 补 `schema_object_for_entry(...)`
- 补 `variant_schema_variants_for_entry(...)`

现在顶层 shape 的访问已经比较整齐了，但字段级测试里还有一条高频重复路径：

```rust
bundle
    .object_schema("tool_result")
    .and_then(serde_json::Value::as_object)
    .and_then(|schema| schema.get("properties"))
    .and_then(serde_json::Value::as_object)
```

还有另一条类似路径：

```rust
bundle
    .object_schema("tool_result")
    .and_then(serde_json::Value::as_object)
    .and_then(|schema| schema.get("definitions"))
    .and_then(serde_json::Value::as_object)
```

这些都说明：虽然顶层 contract 已经收口，但 object schema 的常见读取路径还没被提升成正式 API。

## 这次改了什么

在 `crates/protocol/src/lib.rs` 里新增了三类 helper：

- `object_schema_properties(...)`
- `object_schema_properties_for_entry(...)`
- `object_schema_definitions(...)`

然后把 `protocol` 里检查：

- `planner_context_packet`
- `session_compaction`
- `session_snapshot`
- `tool_call`
- `tool_result`

这些 object schema 字段的测试都改成直接走 helper。

同时 `tool_result` 的 nested error / enum 守卫也不再自己手拆 `definitions`。

## 为什么这片值得做

因为 schema contract 的“主线收口”不只是减少顶层 key/shape 分发，更重要的是把稳定、重复出现的 JSON 访问路径提升成语义化 API。

如果不做这层 helper，测试虽然能跑，但会产生两个问题：

1. 每个调用点都要自己知道 JSON 结构细节。
2. 将来一旦 schema 内部组织方式调整，测试会在很多地方一起裂开。

把 `properties` / `definitions` 读取提升到 `protocol` 层后，`cli` 和 `protocol` 的测试都会更像“消费 contract”，而不是“重新解析一遍 contract”。

## 这次验证

最小验证仍然保持三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，`properties` 和 `definitions` 这种 schema 内部节点，本质上就是“半稳定协议”。一旦项目里有多处测试都在重复读取它们，就适合提升成 helper，因为这代表调用方已经默认把它们当成稳定结构使用了。

第二，测试也有“抽象层级”。好的协议测试最好验证“语义入口是否存在”，而不是在每个测试里都复制一条原始 JSON 导航路径。否则测试本身会变成另一份难维护的实现细节。
