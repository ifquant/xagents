# 0369-align-object-property-guards-with-entry-helpers

这次提交继续做的是“把已经存在的 helper 变成默认消费路径”，对应的是 object schema 的属性守卫。

前面我们已经有了：

- `object_schema_properties(...)`
- `object_schema_properties_for_entry(...)`
- `object_schema_type_for_entry(...)`

但仓库里还有一组很显眼的字段级测试没有切到 entry 语义：

- `planner_context_packet`
- `session_compaction`
- `session_snapshot`
- `tool_call`
- `tool_result`

这些测试虽然已经从原始 JSON 路径提升到了 `object_schema_properties(...)`，但仍然是 key-based 调用。

## 这次改了什么

这次没有新增 helper，而是把这些 object 字段守卫真正迁到 entry 视角：

- 在 `protocol` 里先取对应的 contract entry
- 再调用 `object_schema_properties_for_entry(...)`

这样字段级 object schema 守卫和前几轮对齐后的 top-level shape / lookup 守卫，就统一站在同一套 contract entry 语义上了。

同时 `cli` 这边也把对应的 object schema 属性检查切到 entry helper，不再继续直接传字符串 key。

## 为什么这片值得单独提交

因为 helper 体系最容易出现一种“半收口”状态：

- 关键路径已经有 entry helper
- 但大量字段级测试还停留在 key helper

这种状态短期没问题，长期会让仓库里同时存在两套消费风格。把字段级 object 守卫也迁过去，才能让 entry contract 真正成为默认入口。

## 这次验证

最小验证仍然保持三条：

```bash
cargo fmt --check
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli
```

## 补充知识

第一，重构做到后半段时，新增 API 的收益会递减，真正重要的是把剩余主要调用点迁完。否则 helper 只是“存在”，不是“主路径”。

第二，字段级守卫特别适合迁到 entry 语义，因为它们本来就是在验证 contract。既然是 contract 测试，就应该尽量通过 contract entry 进入，而不是继续从字符串 key 开始。
