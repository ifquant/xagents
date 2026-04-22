# 0347 Cover Protocol SchemaBundle Top-Level Shapes

这次继续做大粒度对齐，但落点回到 `protocol` 自己，而不是 CLI 展示层。

前面已经有两类保护：

- `protocol` 侧锁住了 `SchemaBundle` 的顶层 key、`properties`、`required` 和属性集合
- `cli` 侧锁住了 pretty-json 顶层 schema shape：
  - `execution_event` 继续暴露 `oneOf`
  - 其余五个顶层 schema 继续保持 `type = object`

但协议层自己还缺一条“shape 级别”的直接测试。这样如果未来 `export_schema_bundle()` 在 protocol 层就把顶层 schema 形状导错了，CLI 当然也会报错，但问题会先表现成展示层回归，而不是更靠近源头的协议层回归。

这次新增测试 `schema_bundle_exposes_expected_top_level_schema_shapes()`，直接对 `export_schema_bundle()` 的结果断言：

1. `execution_event` 仍然暴露 `oneOf`
2. 下面五个顶层 schema 仍然保持 `type = object`
   - `planner_context_packet`
   - `tool_call`
   - `tool_result`
   - `session_snapshot`
   - `session_compaction`

这样现在 “顶层 shape” 这件事在两层都被锁住了：

- `protocol` 负责定义
- `cli` 负责展示

哪一层出问题，都会在离源头最近的位置先报。

这片只改 `crates/protocol` 和教程，不改 CLI、runtime、planner、session、README。

验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo test
```
