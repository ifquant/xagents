## 背景

前面几轮已经把恢复态 `status-check` 做得比较稳了：

- `what next` / `当前状态` 这类请求会直接从 memory 回答
- 连续追问 `then what` / `然后呢` 也能沿用 `status_answer_count` 走 memory-based status path
- unfinished queue 在明确 `continue` / `resume` 时可以直接恢复

但还剩一个实际使用里的小噪声：  
用户先问了当前状态，AI 也把“接下来会做什么”讲清楚了，接着用户只回一句 `go ahead` / `那就继续`。这其实不是一个需要 planner 重新理解的新任务，而只是“按刚才你说的继续做”。

如果这时 planner budget 已经很低，再走一次 planner route 就很浪费。

## 主要目标

把这类“看完状态后的低信息量确认继续”直接接到 resumed queue continuation 上。

也就是：

1. 只有已经有 `status_answer_count > 0`
2. 只有 planner budget 已经很低
3. 只有请求确实是低信息量确认词

才允许 runtime 直接恢复 active queue，跳过一次额外 planner。

## 改动概览

- 在 `crates/runtime/src/lib.rs` 里新增 `request_prefers_status_answer_resume_confirmation(...)`
- 这条规则要求：
  - `prior_status_answers > 0`
  - `remaining_planner_rounds <= 1`
  - 请求匹配 `go ahead` / `continue then` / `那就继续` 这类确认词
- 命中后，runtime 会复用已有的 `planning_artifact_from_memory(...)`，直接走 `QueueUpdateAction::Resume`
- 对照负例也补了：如果没有任何 status answer history，即使用户说 `go ahead`，也不能误判成 direct resume
- README 和本教程同步记录了这条策略

## 关键知识

### “状态查询”之后的确认词，不应该再被当成完整新请求

像 `go ahead` 这种词本身信息量极低。  
如果没有前文，它几乎什么都说明不了；但如果前一轮刚刚明确回答了“接下来要做什么”，它的真实语义就是“按你刚才说的继续”。

这种语义依赖上下文，不适合总是交给 planner 重新解释。  
在 low-budget 场景下，runtime 直接用恢复态 memory 做窄判定，反而更稳定。

### 为什么这里仍然加了 `remaining_planner_rounds <= 1`

因为这条策略是一个成本优化，不是全面放宽语义。

如果 planner budget 还很充足，让 planner 再理解一次也未必是坏事；  
只有在最后一两轮 budget 下，才值得为了这类低信息量确认词专门走“直接恢复 unfinished queue”的快路径。

这能把“更激进的 continuation 策略”限制在最需要省预算的场景里。

## 补充知识

### 负例测试比正例测试更重要

这类恢复策略最容易出的问题不是“正例跑不通”，而是“误判太多”。  
所以这次除了正例：

- 先 `what next`
- 再 `go ahead`
- 应该 direct resume

还专门补了负例：

- 没有任何 status history
- 直接 `go ahead`
- 不能 direct resume

这样才能保证这条规则真的是“状态答复后的确认继续”，而不是把所有模糊短句都吸进 resumed queue。

## 验证

执行了以下验证：

```bash
cargo test -p xagents-runtime --lib low_budget_status_follow_up_confirmation_resumes_queue_directly -- --nocapture
cargo test -p xagents-runtime --lib low_budget_status_follow_up_confirmation_without_history_uses_planner -- --nocapture
cargo test -p xagents-runtime --lib what_next_status_check_does_not_resume_unfinished_queue_directly -- --nocapture
cargo test -p xagents-runtime --lib low_budget_preplanned_wrap_up_request_resumes_queue_directly -- --nocapture
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有把这类“状态后的确认继续”继续下推成单独的 trace/query 维度；当前还是通过 resume 相关事件和 reason 文本观察
- 这次也没有把相同策略扩到 planner 侧的 artifact 生成，因为这里更适合由 runtime 直接复用已有 queue memory 做窄判断
