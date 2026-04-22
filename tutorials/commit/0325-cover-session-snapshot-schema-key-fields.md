# 背景

前两片已经把 `PlannerContextPacket` 和 `SessionCompaction` 的关键 schema 字段锁住了。

但恢复链里还有一个同样关键的持久化对象：`SessionSnapshot`。它决定 resume 时能不能正确拿到：

- 当前 `state`
- 已完成 turn 数
- `last_compaction_seq`
- `events_written`

如果这些字段在 schema 导出时漂掉，下游虽然还看得到一个 `session_snapshot` 对象，但已经失去最核心的恢复语义。

# 主要目标

补一条 protocol 测试，锁住 `SessionSnapshot` schema 里的恢复关键字段。

# 改动概览

这次只改了两处：

- `crates/protocol/src/lib.rs`
- `tutorials/commit/0325-cover-session-snapshot-schema-key-fields.md`

新增测试 `session_snapshot_schema_exposes_resume_recovery_fields()`，直接检查导出的 `session_snapshot` schema `properties`，确认至少仍包含：

- `session_id`
- `task_id`
- `seq`
- `turns_completed`
- `last_compaction_seq`
- `state`
- `final_output`
- `events_written`

# 关键知识

`SessionSnapshot` 的价值不在于“它是一个 JSON 文件”，而在于它承载当前恢复进度和压缩边界。

所以这里锁的不是任意字段，而是 resume/replay 真正依赖的那一组核心恢复字段。

# 补充知识

协议导出最容易漏的往往是“看起来只是持久化内部状态”的对象。但对回放工具、审计脚本和状态检查器来说，这些对象反而最重要，因为它们决定“系统认为自己现在走到了哪里”。

# 验证

本次验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有继续把 `SessionSnapshot` 的每个字段都逐一锁死，只先覆盖恢复链最关键的 resume/recovery 字段。
