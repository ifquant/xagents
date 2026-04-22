# 0337 Cover CLI ToolCallCompleted Schema Visibility

本次提交补的是 `cli` 侧 `schema` pretty-json 输出的一处邻近缺口。

前面 `protocol` 已经在 `execution_event` 的字段级 schema 测试里锁住了 `ToolCallCompleted`，要求它持续暴露 `call_id` 和 `result`。但 `cli` 侧的 pretty-json 可见性测试还只检查了 `CoordinatorObservationRecorded` 和 `TaskQueueRecorded`，没有把 `ToolCallCompleted` 一起纳入，所以命令行输出这层还没有完全对齐协议契约。

这次改动只做一件事：在 `crates/cli/src/main.rs` 的测试里继续解析 `execution_event.oneOf`，找到 `ToolCallCompleted` 这个 variant，并断言它的 `properties` 里仍然包含：

- `call_id`
- `result`

这样可以确保：

1. `protocol` 说要暴露的执行事件字段，`cli` pretty-json 输出里也确实还看得见。
2. 后续如果 schema 导出改坏了 `ToolCallCompleted` 这一支，CLI 测试会直接报错，而不是等到用户手工检查命令输出才发现。

这片是纯测试补强，没有改运行时逻辑，也没有扩 schema 本身。

验证命令：

```bash
cargo test -p xagents-cli schema_bundle_pretty_json_exposes_execution_event_variants
cargo fmt --check
cargo test
```
