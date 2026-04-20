# 0145: 把 dominant resume stop reason 接回恢复确认策略

这一提交做的事很直接：不再只把 `resume_stop_reason` 当成 trace/query 里的分析信号，而是把它正式推进回 runtime / planner 的恢复确认策略。

## 为什么要做

前几轮我们已经把两类停止来源收口成了 typed signal：

- `HistoryBasedConfirmation`
- `RepeatedContinuationPreservingConfirmation`

而且这些 stop reason 也已经能在 trace-search 里做过滤、聚合和复合分组。

问题是，到那一步为止，它们主要还是“分析面上的一等公民”，不是“行为面上的一等公民”：

- replay 能看出来为什么 stop
- query 能统计哪类 stop 更常见
- 但 planner/runtime 真正处理下一轮弱确认词时，仍然主要依赖 source history、control history、append state

这会留下一个空洞：

- 如果 source/control history 不完整，但 stop reason 已经很明确
- planner/runtime 仍然可能把 `ok` / `好的` / `行` 这类弱确认词按旧逻辑放过去
- 结果就是 query 里已经知道“这条链该收口了”，行为层却还没完全跟上

这一提交就是把这个洞补上。

## 改了什么

### 1. 把 dominant stop reason 放进恢复态协议

`SessionMemoryPacket`、`PlannerObservation::ResumedInput`、`PlannerContextPacket` 现在都会显式带：

```rust
dominant_resume_stop_reason: Option<ResumeStopReason>
```

这意味着 stop provenance 不再只是 trace node 上的一条附加信息，而是恢复态 planner input 的顶层字段。

### 2. runtime 会从历史事件重建 dominant stop reason

runtime 在回放 session 事件时，现在会统计：

- planner decision 里的 `control.resume_stop_reason`
- queue event 里的 `resume_stop_reason`

然后把出现次数最多的那条 stop reason 收口成 `dominant_resume_stop_reason`。

这一步的意义是：

- query 面看到的 dominant stop pattern
- runtime memory 里重建出来的 dominant stop pattern

终于开始使用同一种 typed 结果，而不是各自做不同粒度的猜测。

### 3. planner 开始直接消费 dominant stop reason

在 built-in planner 的弱 resumed confirmation 分支里，现在多了一条 typed fallback：

- 如果 dominant stop reason 已经是 `HistoryBasedConfirmation`
- 即使 `resume_confirmation_source_history` / `plan_control_kind_history` 不完整
- planner 仍然可以直接前置一个 `ResumedHistoryConfirmationFollowUp + Stop`

同理：

- 如果 dominant stop reason 是 `RepeatedContinuationPreservingConfirmation`
- 且 append state 已经到 `Multiple`
- planner 也会继续收口成 repeated-append stop，而不是继续追加确认链

也就是说，stop reason 现在不只是“结果说明”，而是“下一轮怎么路由”的直接输入。

### 4. runtime shortcut 也开始尊重这条 stop signal

之前 runtime 的 direct-resume shortcut 已经会在 `multiple append` 下拦住弱确认词。

这次又补了一层：

- 如果 dominant stop reason 已经明确是 `HistoryBasedConfirmation`
- 那么 `ok` / `好的` / `行` 这类弱确认词不再允许绕过 planner

这样 runtime 不会和 planner 打架：

- planner 想 stop
- runtime 却偷偷 direct resume

这类分叉现在被进一步收紧了。

## 这次最重要的认识

当一个信号已经被证明值得进入 query/aggregate 面时，下一步通常不是继续堆更多 group-by，而是问一句：

> 这个信号能不能反过来改变系统行为？

`dominant_resume_stop_reason` 就是这个阶段的典型例子。

如果它只存在于分析面，那它只能帮助人解释过去。
一旦它进入 planner/runtime，它才开始帮助系统避免重复犯同样的 continuation 错误。

## 验证

这次跑过的验证包括：

```bash
cargo fmt
cargo test -p xagents-core --lib
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test
```

## 这一提交之后的状态

现在恢复确认相关的 stop 信号已经分成三层：

1. `resume_stop_reason`
   - 单次 stop event 的显式 provenance

2. `dominant_resume_stop_reason`
   - 当前恢复链最主要的 stop interpretation

3. policy consumption
   - runtime / planner 会直接用这条 dominant signal 决定弱确认是否还能 direct resume，或者该不该 frontload stop

这才算真正把“trace 上看得见的停止模式”推进成了“行为上会影响下一轮的停止模式”。
