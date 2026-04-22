# 背景

`TaskQueueRecorded` 的 `Stop` 分支现在会把 `resume_stop_reason` 暴露给 replay、trace node 和 `PlanningTraceSummary`。这是 stop-aware resumed confirmation 行为可见性的基础。

问题是，旧版 JSONL 事件里没有 `resume_stop_reason`。如果恢复历史 session 时把“缺字段”误当成“有 stop 原因”，就会在 summary、aggregate、CLI 里制造假的 stop-aware outcome。

# 主要目标

补一条 `crates/session` 的 legacy replay 测试，确认旧版 `TaskQueueRecorded` 在：

- `queue_update_action = Stop`
- 但缺少 `resume_stop_reason`

时，系统会保守回落，而不是伪造一个 stop-aware 结果。

# 改动概览

这次只改了两处：

- `crates/session/src/lib.rs`
- `tutorials/commit/0306-cover-session-legacy-stop-task-queue-replay.md`

新增测试 `resume_accepts_legacy_stop_task_queue_without_stop_reason()`，它会直接写入一条旧版 `TaskQueueRecorded` JSONL，并故意省略：

- `resume_provenance`
- `resume_confirmation_source`
- `plan_control_kind`
- `resume_stop_reason`

然后断言：

- replay 后这些字段都默认回落到 `None`
- trace node 仍能稳定生成
- node summary 里 `stop_outcome=none`
- `PlanningTraceSummary.outcome == None`

# 关键知识

当前 `session` 的 stop-aware outcome 不是由 `queue_update_action = Stop` 单独决定的，而是由 `resume_stop_reason` 决定的。也就是说：

- `Stop + 有 typed reason` 才能映射成明确 stop-aware outcome
- `Stop + 没有 typed reason` 只能保守地保持空值

这条边界很重要，因为它避免把所有历史 stop 事件都误解成新引入的 resumed confirmation 行为。

# 补充知识

兼容性测试要特别留意“假阳性”。很多时候代码不会崩，但会把老数据解释得过于积极，最后把分析面板、聚合统计、CLI 展示都带偏。对历史数据来说，宁可少解释，也不要乱解释。

另一个实用点是：直接喂旧 JSONL，比构造新结构体再序列化更贴近真实故障面。这样测到的是文件兼容性，而不是仅仅测 API 级 round trip。

# 验证

本次验证命令：

```bash
cargo test -p xagents-session resume_accepts_legacy_stop_task_queue_without_stop_reason
cargo fmt --check
cargo test -p xagents-session --lib
```

# 未覆盖项

这次没有扩到 CLI trace 输出的专门断言，也没有新增 aggregate/query 针对该 legacy stop 事件的额外测试；只覆盖了 `resume(...)`、trace node 和 `PlanningTraceSummary` 的主兼容链路。
