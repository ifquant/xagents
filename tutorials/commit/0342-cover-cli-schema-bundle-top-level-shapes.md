# 0342 Cover CLI SchemaBundle Top-Level Shapes

这次继续补 `cli` 侧 `schema` pretty-json 的顶层契约，不过比上一片再收紧一格。

上一片已经锁住了 CLI 输出里六个顶层对象都还存在：

- `execution_event`
- `planner_context_packet`
- `session_compaction`
- `session_snapshot`
- `tool_call`
- `tool_result`

但“对象还在”不等于“shape 没漂”。如果后续某次导出把顶层 schema 的结构搞坏了，比如：

- `execution_event` 不再暴露 `oneOf`
- 其他顶层 schema 不再保持 `type = object`

那么之前的存在性测试仍然可能通过，用户实际拿到的 schema 形状却已经不对了。

这次新增的 CLI 测试直接检查 pretty-json 顶层 schema shape：

1. `execution_event` 仍然暴露 `oneOf`
2. `planner_context_packet`
3. `session_compaction`
4. `session_snapshot`
5. `tool_call`
6. `tool_result`

这五个非事件 schema 仍然都带 `type = object`

这样现在 CLI 这一层就同时锁住了：

- 顶层 key 还在
- 顶层值仍然是 schema object
- 顶层 schema shape 仍然符合预期
- 子 schema 的关键字段仍然可见

这一片仍然只是测试补强，没有改 protocol、runtime、planner、session 或 README。

验证命令：

```bash
cargo test -p xagents-cli schema_bundle_pretty_json_preserves_top_level_schema_shapes
cargo fmt --check
cargo test
```
