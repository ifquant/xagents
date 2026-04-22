# 背景

`TaskQueueRecorded` 的 `Resume` 分支会驱动 trace summary 里的 `resume_count`、`resume_provenance` 和 `resume_confirmation_source`。新格式事件会把这些 typed signal 一起写进去，但旧 JSONL 没有。

风险不在于反序列化崩掉，而在于恢复历史 session 时把“缺字段”错误解释成某种明确的 resumed provenance，进而污染 query / aggregate / CLI 展示。

# 主要目标

补一条 `crates/session` 的 legacy replay 测试，确认旧版 `TaskQueueRecorded` 在：

- `queue_update_action = Resume`
- 缺少 `resume_provenance`
- 缺少 `resume_confirmation_source`

时，系统会：

- 仍然保留 `resume_count`
- 但不会伪造 provenance 或 confirmation source

# 改动概览

这次只改了两处：

- `crates/session/src/lib.rs`
- `tutorials/commit/0307-cover-session-legacy-resume-task-queue-replay.md`

新增测试 `resume_accepts_legacy_resume_task_queue_without_resume_provenance()`，直接写入一条旧版 `TaskQueueRecorded` JSONL，并故意省略所有 resumed metadata。

随后断言：

- replay 后 `queue_update_action == Resume`
- `resume_provenance == None`
- `resume_confirmation_source == None`
- trace node 仍被识别成 `ResumePlan`
- `PlanningTraceSummary.resume_count == 1`
- 但 summary 里的 provenance/source 仍为空

# 关键知识

这里有个边界要分清：

- `Resume` 是动作事实
- `resume_provenance` / `resume_confirmation_source` 是动作原因

旧数据如果只保留了“发生了 Resume”，那我们只能确定动作，不应该倒推出原因。否则后续统计会把历史事件误分到 `ExplicitContinue`、`LowBudget` 或 `HistoryBased` 这些新语义桶里。

# 补充知识

兼容性回放里，保留“已知事实”同时拒绝“过度推断”是很常见的设计。也就是：

- 能保留 `resume_count`
- 但不能凭空补全 reason/source

这种测试对 trace/query 系统尤其重要，因为分析面一旦被假数据污染，问题通常不是编译失败，而是运营和调试判断被带偏。

# 验证

本次验证命令：

```bash
cargo test -p xagents-session resume_accepts_legacy_resume_task_queue_without_resume_provenance
cargo fmt --check
cargo test -p xagents-session --lib
```

# 未覆盖项

这次没有扩到 CLI trace 输出的专门断言，也没有新增 aggregate/query 针对该 legacy resume 事件的额外测试；只覆盖了 `resume(...)`、trace node 和 `PlanningTraceSummary` 这条主兼容链路。
