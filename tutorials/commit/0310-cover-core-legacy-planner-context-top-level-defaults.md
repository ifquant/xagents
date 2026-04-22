# 背景

`PlannerContextPacket` 顶层现在也带了一组 resumed typed fields，例如：

- `status_answer_count`
- `resume_provenance_history`
- `resume_confirmation_source_history`
- `plan_control_kind_history`
- `dominant_resume_confirmation_pattern`
- `dominant_resume_stop_reason`
- `resumed_append_state`

之前的测试已经覆盖了 `ResumedInput` 观察分支里的默认值，但还没有直接锁定“顶层 packet 自己缺字段时”的兼容契约。

# 主要目标

补一条 `crates/core` 单测，确认旧版 `PlannerContextPacket` 在 observation 不是 `ResumedInput` 的情况下，顶层 resumed typed fields 仍会稳定默认回落。

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0310-cover-core-legacy-planner-context-top-level-defaults.md`

新增测试 `legacy_planner_context_packet_defaults_top_level_resumed_fields()`，它直接反序列化一个旧版 `PlannerContextPacket` JSON：

- `observation = InitialInput`
- 不提供任何顶层 resumed typed fields

然后断言这些字段都会回落到默认值。

# 关键知识

这里补的是“顶层 packet 契约”和“具体 observation 契约”的分离：

- `PlannerObservation::ResumedInput` 自己有一组默认字段
- `PlannerContextPacket` 顶层也有一组默认字段

这两层虽然语义相关，但不是同一件事。只测其中一层，不足以保证另一层的历史兼容性。

# 补充知识

兼容性测试最好避免只覆盖最常见分支。因为很多回归正是出现在“一个类型的新字段被加到顶层，但只有某个热门分支被测试到了，其他分支没有”。这次用 `InitialInput`，就是为了把 observation 内部默认值和 packet 顶层默认值拆开验证。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core legacy_planner_context_packet_defaults_top_level_resumed_fields
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 `session` replay，也没有补 CLI / protocol 层的额外断言；只把 `PlannerContextPacket` 顶层 resumed typed fields 的 core 级兼容契约补齐。
