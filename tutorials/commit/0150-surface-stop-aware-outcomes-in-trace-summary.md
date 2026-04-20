# 0150: 把 stop-aware outcome 直接接进 trace summary

这一提交继续沿 resumed confirmation / stop-pattern 主线往前推，但目标不是再扩 query，而是把上一轮已经 typed 化的 stop-aware finish outcome 真正接到 replay 主路径。

前一轮里，planner 已经把两类 stop-aware finish artifact 的顶层结果语义拆开了：

- `HistoryBasedConfirmation`
  - `done_condition = history-based confirmation flow acknowledged and stopped`
- `RepeatedContinuationPreservingConfirmation`
  - `done_condition = repeated continuation-preserving confirmation flow stopped without extending the queue`

但如果 session / trace summary 还是只保留泛化的 outcome，那么 replay 看到的仍然只是“有个 stop queue event”，而不是“这是哪一类 stop-aware closure”。

## 这次改了什么

这次只动 `session` 展示层，不回头改 runtime / brains 主路由。

### 1. `TaskQueueRecorded` trace node 直接显示 stop-aware outcome label

在 `crates/session/src/lib.rs` 里给 queue trace summary 加了一个小的 typed label：

- `history-based-clean-stop`
- `repeated-continuation-preserving-stop`

所以 trace node 现在会直接打印：

```text
stop_outcome=history-based-clean-stop
```

或者：

```text
stop_outcome=repeated-continuation-preserving-stop
```

这样 replay 不必再去读整段 `done_condition` 文案猜语义。

### 2. `PlanningTraceSummary.outcome` 也会接住这类 stop queue

当 trace 上出现 `QueueUpdateAction::Stop`，而且它带有 `resume_stop_reason` 时，summary 会把 outcome 直接落成相同的 typed label。

这意味着 CLI 现有的：

```text
trace_outcome=...
```

现在就能直接显示：

```text
trace_outcome=history-based-clean-stop
```

而不需要再新增新的 query 维度或额外字段。

## 为什么这样收口

这里刻意没有再引入一个新的 summary 字段，比如 `stop_outcome`。

原因很简单：

1. `PlanningTraceSummary` 已经有 `outcome`
2. CLI 已经会打印 `trace_outcome`
3. 这轮需求只是把 stop-aware finish 变成 replay 一等信号，不是再造一套新的 query 面

所以最稳的做法，是把 typed stop-aware closure 直接并入现有 `outcome` 语义。

## 测试

新增并更新的 coverage 主要锁两件事：

1. trace node 会直接显示 `stop_outcome=...`
2. summary 会在 stop queue 上落成对应的 typed outcome

验证命令：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test
```

## 这一提交的边界

包含：

- `session` trace node 对 stop-aware outcome 的直接显示
- `PlanningTraceSummary.outcome` 对 stop-aware queue stop 的收口
- README 同步

不包含：

- 新的 query filter / group-by
- runtime shortcut 变化
- planner artifact 结构变化

所以这一刀仍然是一个小而完整的 replay 可见性 slice，而不是再把分析面铺开。
