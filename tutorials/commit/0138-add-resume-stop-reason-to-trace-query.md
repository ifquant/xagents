# 0138: 把 `resume_stop_reason` 提升为 trace-query 正式维度

本次提交把上一轮刚进入 trace detail 的 `resume_stop_reason`，继续推进到了 `session` summary、`trace-search` query、aggregate 和 CLI 主路径。

## 为什么要继续做这一层

上一轮已经能在单条 trace 的 detail 里看见：

- `HistoryBasedConfirmation`
- `RepeatedContinuationPreservingConfirmation`

但这还不够用。因为一旦想回答下面这种问题：

- 最近 stop 更多是 history-based 收口，还是 repeated append 触发的收口？
- 某段时间窗口里，哪种 stop reason 在增多？
- 某类 trace-search 结果里，stop 原因分布是什么？

如果 `resume_stop_reason` 只存在于 detail view，就只能逐条点开 trace 手工看，没法像 `resume_confirmation_source`、`plan_control_kind` 那样在 query 层直接用。

所以这一轮的目标很明确：让 `resume_stop_reason` 也成为正式的 trace-query 维度。

## 这次改了什么

### 1. `PlanningTraceSummary` 直接保存 `resume_stop_reason`

在 `crates/session/src/lib.rs` 里，`PlanningTraceSummary` 和 `PlanningTraceQuery` 现在都显式带上了：

```rust
pub resume_stop_reason: Option<ResumeStopReason>
```

这意味着 summary 层已经不需要每次回放 events 才知道一条 trace 的 stop reason。

### 2. summary 更新逻辑同时兼容两条来源

`resume_stop_reason` 不是只有一条来源。

当前 summary 更新逻辑会优先从：

- `PlannerDecisionRecorded.decision.control.resume_stop_reason`

读取这条信号；

如果 queue event 本身是：

- `TaskQueueRecorded { queue_update_action: Stop, resume_stop_reason: ... }`

也会把它补进 summary。

这样做的价值是：即使未来不同 replay 路径、不同 provider 或不同 event 粒度略有差异，summary 也不会轻易丢掉 stop provenance。

### 3. `trace-search` 可以直接 filter / group-by / aggregate

这轮之后，`resume_stop_reason` 已经像别的正式维度一样可用：

- filter：按 `resume_stop_reason` 精确筛 trace
- group-by：按 `resume_stop_reason` 聚合
- aggregate：直接输出 stop reason 的 counts
- comparison：baseline / delta 也会带 stop reason 分布变化

从使用角度看，重点不是“多了一个字段”，而是 stop provenance 终于能参加跨 session 统计了。

## CLI 层有什么变化

`crates/cli/src/main.rs` 这轮补了三件事：

### 1. `trace` / `trace-search` 新增 `--resume-stop-reason`

现在可以直接传：

```bash
xagents trace-search --resume-stop-reason HistoryBasedConfirmation
```

或：

```bash
xagents trace-search --resume-stop-reason RepeatedContinuationPreservingConfirmation
```

### 2. 新增 `resume-stop-reason` group-by

现在可以直接做：

```bash
xagents trace-search --group-by resume-stop-reason
```

### 3. aggregate/comparison 输出 stop reason 统计

CLI 会直接打印：

- `stats_resume_stop_reason_*`
- `baseline_stats_resume_stop_reason_*`
- `delta_resume_stop_reason_*`

这让 stop provenance 不再只是 detail 里的可读信息，而是正式统计口径。

## 测试是怎么补的

这轮补了两类测试。

### 1. summary/query filter 测试

`session_trace_query_filters_by_resume_stop_reason`

它验证：

- 两条 trace 拥有不同 `resume_stop_reason`
- query 指定 `RepeatedContinuationPreservingConfirmation` 时
- 只会返回对应 trace

这个测试锁住的是“filter 真能用”，而不是只在结构体里多一个字段。

### 2. store/search grouping 测试

`search_supports_resume_stop_reason_grouping`

它验证：

- 两个 session 分别写入两种不同的 stop reason
- `group_by: ResumeStopReason` 能产出正确 grouped key
- aggregate stats 里的 `resume_stop_reason_counts` 也同步正确

这个测试锁住的是“跨 session 聚合真的成立”。

## 一个容易忽略的点

`resume_stop_reason` 和 `resume_confirmation_source` 不是一回事。

例如：

- `resume_confirmation_source` 说的是“这条恢复确认链最初是 low-budget 还是 history-based”
- `resume_stop_reason` 说的是“这次为什么被收口成 stop”

这两个信号相关，但不等价。

如果只看 source，不看 stop reason，就没法分清：

- 是 history-based confirmation 自己就该 stop
- 还是 continuation-preserving append 叠太多次后才触发 stop

所以这轮把 `resume_stop_reason` 提到 query 层，实际上是在把“stop 的直接原因”从辅助细节提升成可分析的主信号。

## 验证命令

本次提交使用了这些验证：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
cargo test
```

## 额外补充的入门知识

### 1. 为什么很多 trace 维度最后都要进 summary，而不是只存在 event detail

因为 detail 适合解释单条 trace，summary 才适合做：

- filter
- sort
- group-by
- aggregate
- comparison

一个字段如果迟迟不进 summary，它在系统里通常就还不是“一等分析维度”。

### 2. 为什么 `grouped_counts` 和 `stats.*_counts` 要同时断言

因为这两者不是完全同一个东西：

- `grouped_counts` 验证 group-by key 是否正确
- `stats.resume_stop_reason_counts` 验证 aggregate 统计口径是否正确

很多回归只测其中一个是锁不住的。这里两边都断言，才能确认 query 面和 aggregate 面真的一起打通了。
