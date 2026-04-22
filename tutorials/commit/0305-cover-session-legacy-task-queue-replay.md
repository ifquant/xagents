# 背景

`TaskQueueRecorded` 现在会携带一组 stop-aware resumed metadata，例如 `resume_provenance`、`resume_confirmation_source`、`plan_control_kind` 和 `resume_stop_reason`。这些字段是后面 replay、trace summary、aggregate/query 判断 resumed 行为的重要 typed signal。

但老的 JSONL 事件里没有这些字段。如果 `FileSessionStore::resume(...)` 只能接受新格式，历史 session 一恢复就会在 trace 重放阶段出错。

# 主要目标

补一条 `crates/session` 的 legacy replay 测试，确认旧版 `TaskQueueRecorded` 缺少上述 typed metadata 时：

- 事件仍能成功恢复
- 缺失字段会稳定回落到 `None`
- trace node 不会被误判成 `ResumeAppendPlan`
- `PlanningTraceSummary` 不会把旧事件错误统计成 resumed append

# 改动概览

这次只改了两处：

- `crates/session/src/lib.rs`
- `tutorials/commit/0305-cover-session-legacy-task-queue-replay.md`

新增测试 `resume_accepts_legacy_task_queue_without_resume_metadata()`，它会直接写一条旧版 `TaskQueueRecorded` JSONL：

- 保留 `queue_update_action = Append`
- 故意省略 `resume_provenance`
- 故意省略 `resume_confirmation_source`
- 故意省略 `plan_control_kind`
- 故意省略 `resume_stop_reason`

然后断言：

- replay 后事件字段都默认成 `None`
- trace node kind 是普通 `Plan`
- trace summary 里的 resumed metadata 仍是空
- `resumed_append_count == 0`

# 关键知识

`Append` 这个动作本身不等于 “resumed append follow-up”。当前 `session` 的 trace 分类逻辑里，只有当：

- `queue_update_action == Append`
- 并且 `plan_control_kind` 是 resumed confirmation follow-up 的几种专用枚举

才会把节点识别成 `ResumeAppendPlan`，并把统计写进 `resumed_append_count`。

所以旧事件缺少 typed metadata 时，正确行为不是“猜一个 resumed append”，而是保守地按普通 `Plan` 处理。

# 补充知识

直接写 JSONL 做 replay 测试，有一个很实际的好处：它测到的是“真实历史文件兼容性”，而不是只测内存中构造的新结构体。这样能更早发现 serde 默认值、event enum tag、trace summary 回退逻辑之间的不一致。

另外，兼容性测试里优先断言“不会误判”通常比断言“推断出更多信息”更重要。历史数据缺字段时，保守回落通常比过度猜测安全。

# 验证

本次验证命令：

```bash
cargo test -p xagents-session resume_accepts_legacy_task_queue_without_resume_metadata
cargo fmt --check
cargo test -p xagents-session --lib
```

# 未覆盖项

这次没有扩到 `crates/core` 的单独 serde 单元测试，也没有去补 session aggregate / CLI 侧针对该 legacy 事件的额外展示断言，只覆盖了 `resume(...)`、trace node 和 `PlanningTraceSummary` 这一条主 replay 链路。
