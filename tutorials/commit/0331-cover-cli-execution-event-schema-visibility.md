# 背景

前两片已经把 CLI 的 schema pretty-json 可见性补到了：

- `planner_context_packet`
- `session_compaction`
- `tool_call`
- `tool_result`

但 `execution_event` 还是缺少同层级的 CLI 输出断言。protocol 侧虽然已经锁了它的字段级 schema，但 CLI 这边还没有确认 pretty-json 输出里真的把这些 variant schema 暴露出来。

# 主要目标

补一条 CLI 测试，锁住 `execution_event` 在 pretty-json 输出中的关键 variant 可见性。

# 改动概览

这次只改了两处：

- `crates/cli/src/main.rs`
- `tutorials/commit/0331-cover-cli-execution-event-schema-visibility.md`

新增测试 `schema_bundle_pretty_json_exposes_execution_event_variants()`，直接解析 CLI schema pretty-json 输出，检查：

- `execution_event.oneOf` 确实存在
- `CoordinatorObservationRecorded` variant 暴露了
  - `observation`
  - `control_plane_budget`
  - `non_consuming_resumed`
- `TaskQueueRecorded` variant 暴露了
  - `queue_update_action`
  - `resume_confirmation_source`
  - `resume_stop_reason`

# 关键知识

`ExecutionEvent` 和前面的 object schema 不一样，它是枚举导出，CLI 输出里关键结构在 `oneOf` 下面，而不是顶层 `properties`。

所以这类对象不能直接复用 `tool_call` / `session_compaction` 的检查方式，必须按 variant schema 的真实导出形状来断言。

# 补充知识

做 schema 可见性测试时，最容易踩的坑就是“把所有 schema 都当普通 object”。一旦对象本质上是 enum/union，输出结构会完全不同。测试如果不按真实形状去看，就会给出一种虚假的安全感。

# 验证

本次验证命令：

```bash
cargo test -p xagents-cli schema_bundle_pretty_json_exposes_execution_event_variants
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有把 `ExecutionEvent` 的所有 variant 都逐一锁死，只先覆盖恢复/队列链上最关键的两组 event variant。
