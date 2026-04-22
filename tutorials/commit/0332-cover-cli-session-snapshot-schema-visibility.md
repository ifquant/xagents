# 背景

前几片已经把 CLI 的 schema pretty-json 可见性补到了：

- `planner_context_packet`
- `session_compaction`
- `tool_call`
- `tool_result`
- `execution_event`

但 `session_snapshot` 这一条持久化核心对象还没有单独的 CLI 可见性断言。protocol 侧虽然已经有字段级 schema 测试，但 CLI 输出本身还没有确认这些字段真的被 pretty-json 暴露出来。

# 主要目标

补一条 CLI 测试，锁住 `session_snapshot` 在 schema pretty-json 输出里的关键字段可见性。

# 改动概览

这次只改了两处：

- `crates/cli/src/main.rs`
- `tutorials/commit/0332-cover-cli-session-snapshot-schema-visibility.md`

新增测试 `schema_bundle_pretty_json_exposes_session_snapshot_properties()`，直接解析 CLI schema pretty-json 输出，确认：

- `session_snapshot` 是 schema object
- `properties` 里仍然暴露
  - `task_id`
  - `turns_completed`
  - `last_compaction_seq`
  - `events_written`

# 关键知识

`session_snapshot` 和 `session_compaction` 都属于持久化恢复链，但它们的职责不同：

- `session_compaction` 更偏摘要与 memory
- `session_snapshot` 更偏当前进度与恢复边界

所以 CLI 可见性测试也应该分别锁，而不是假设“有一个持久化对象测过就够了”。

# 补充知识

schema 测试分两层：

- protocol 层：确认导出的 schema 契约本身没漂
- CLI 层：确认最终 pretty-json 输出把这些 schema 真实暴露给了使用者

两层都存在时，问题会更早暴露，也更容易定位是在导出层还是展示层出了偏差。

# 验证

本次验证命令：

```bash
cargo test -p xagents-cli schema_bundle_pretty_json_exposes_session_snapshot_properties
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有继续把 `session_snapshot` 的所有字段都逐一锁死，只先覆盖恢复链最关键的几个 snapshot 字段。
