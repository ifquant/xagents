# 0146: 把 dominant resume stop reason 推进到 trace query 主路径

这一提交收的是 Agent 4 那条线：前一轮已经把 `dominant_resume_stop_reason` 推进到了 core/runtime/brains 的行为层，这一轮再把它补成 replay/query/aggregate 的正式信号。

## 这轮解决的问题

前面我们已经有两类 stop 相关信号：

- `resume_stop_reason`
  - 单次 stop event 的显式原因
- `dominant_resume_stop_reason`
  - 当前恢复链里，最主要的 stop interpretation

但在这轮之前，只有前者真正进入了 `trace-search` 主路径。后者虽然已经存在于 runtime / planner packet 里，也已经影响 resumed confirmation policy，却还没在 query 面成为一等公民。

这会带来一个很实际的问题：

- 你能问出“这次 stop 的直接原因是什么”
- 但还不能直接问“系统当前把这条恢复链主要理解成哪类 stop-aware confirmation”

这两者不是一回事。

## 改了什么

### 1. `PlanningTraceSummary` 正式保存 `dominant_resume_stop_reason`

这一轮把 `dominant_resume_stop_reason` 接进了：

- `PlanningTraceSummary`
- `PlanningTraceQuery`
- aggregate stats
- comparison deltas

这样 trace summary 不再只保留 event-level stop reason，也会保留当前 trace 的 dominant stop interpretation。

### 2. trace query 可以直接按它过滤

现在 `trace` / `trace-search` 都支持直接传：

```bash
--dominant-resume-stop-reason HistoryBasedConfirmation
```

或：

```bash
--dominant-resume-stop-reason RepeatedContinuationPreservingConfirmation
```

这一步的意义很简单：

- 以前你只能先筛 `resume_stop_reason`
- 再人工推测这条 trace 的 dominant stop semantics

现在可以直接筛 dominant interpretation。

### 3. group-by 与 aggregate 也同步接通

除了 filter 之外，这轮还补了：

- `dominant-resume-stop-reason` group-by
- aggregate counts
- baseline counts
- delta counts

也就是说，它已经像别的正式分析维度一样进入了 cross-session 统计口径。

## 这和 `resume_stop_reason` 的区别

很容易把这两个字段混掉，但它们职责不同：

- `resume_stop_reason`
  - 关注的是“这次 stop 事件为什么发生”
- `dominant_resume_stop_reason`
  - 关注的是“系统当前把这条恢复确认链主要归到哪种 stop-aware interpretation”

一个更像单次事件原因。
一个更像整条 resumed chain 的主解释。

这一层区分非常重要，因为行为层现在已经开始消费 `dominant_resume_stop_reason`，query 面如果没有它，就会出现：

- 行为层知道自己按什么 stop pattern 在做决策
- 分析层却还只能看离散 event reason

那就没法直接验证策略是否对齐。

## 这轮为什么值得单独做

这不是“又多加了一个筛选条件”那么简单。

真正有价值的是：

- 行为层已经开始用 `dominant_resume_stop_reason` 做决策
- query 面现在终于也能按同一个信号回放和统计

这让后续验证变得更直接：

1. planner/runtime 是否越来越偏向某种 dominant stop interpretation
2. 这种 dominant interpretation 最后是否真的对应预期的 path/outcome
3. 行为策略和 query 观察是否还在同一个语义面上

## 验证

本轮对应的验证包括：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test -p xagents-cli --no-run
```

集成收口仍然依赖全仓：

```bash
cargo test
```

## 一个小知识点

做 trace analytics 时，最好区分三层信号：

1. raw event signal
2. summary-level derived signal
3. policy-consumed dominant signal

如果系统已经在行为层消费第 3 层，但 query 还停在第 1 层，分析就会天然落后一拍。

这轮其实就是把 `dominant_resume_stop_reason` 从“行为层已经知道”补成“分析层也能直接知道”。
