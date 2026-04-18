## 背景

上一轮已经把 delegation 的 request/result 合同 typed 化了：

- `DelegationRequest.result_contract`
- `DelegationResult.result_payload`
- `DelegationObservation.result_contract`
- `DelegationObservation.result_payload`

但 parent queue 在接到 child 结果后，merge 策略还是偏统一：

- delegation 完成后，大多还是按同一种 replanning 方式继续

这还不够像真实的 agent runtime。因为：

- delegated knowledge result
- delegated action result
- delegated summary result

本来就不应该默认走同一种 parent merge 策略。

## 主要目标

这次提交的目标是让 planner/runtime 开始基于 `DelegationResultKind` 分化 queue merge：

- `KnowledgeResult` / `ActionResult`
  走 `Append` 风格 merge
- `SummaryText` / `CriticReview`
  保持 `Replace` 风格 follow-up

这一步的重点不是做复杂智能，而是先把“不同 delegation 结果类型，不再默认同路处理”这条边界立起来。

## 改动概览

### 1. `brains` 现在会对 knowledge/action delegation 结果生成 merge artifact

在 `crates/brains/src/lib.rs` 中：

- 对 `DelegationCompleted` observation 做了专门分支
- 如果 `result_contract.kind` 是：
  - `KnowledgeResult`
  - `ActionResult`

则 built-in `model-backed` planner 会生成一个新的 `PlanningArtifact`：

- queue 中追加一个 `TaskStepKind::Model`
- 这个 model step 的输入就是当前 delegation observation packet

这样 parent side 就会有一个明确的“merge step”，而不是只看到 child 做完了、剩下交给默认逻辑处理。

### 2. 初始 `delegate ...` 请求只在真正的初始/恢复输入时生效

这次还顺手修了一个重要边界：

- `delegate ...` 规则以前只看 `packet.request`
- 所以 delegation 完成后的 follow-up packet 也会被误当成“再次发起新的 delegation 请求”

现在它被限制在：

- `InitialInput`
- `ResumedInput`

这两个场景下才触发。这样 delegation result follow-up 不会再回到“重新生成 delegation step”的错误路径。

### 3. runtime 会按 delegation result kind 选择 `Append` 还是 `Replace`

在 `crates/runtime/src/lib.rs` 的 `CoordinatorObservation::DelegationCompleted` 分支中：

- `KnowledgeResult` / `ActionResult` -> `QueueUpdateAction::Append`
- `SummaryText` / `CriticReview` -> `QueueUpdateAction::Replace`

这意味着：

- knowledge/action child 结果更像是“把新事实接回 parent 继续工作”
- summary/critic child 结果更像是“用新的判断替换当前后续动作”

这就是这次的 queue merge 分化核心。

### 4. runtime 测试同步验证了 append/replace 分叉

这次新增和更新的测试主要覆盖：

- `planner_route_merges_structured_knowledge_delegation_result`
- `model_backed_planner_can_emit_explicit_delegation_step`
- `delegation_completion_can_trigger_replanning`

特别是：

- knowledge delegation 现在会出现 `TaskQueueRecorded(queue_update_action=Append)`
- summary-style delegation 仍然保持 `Replace`

## 关键知识

### 1. `Append` 和 `Replace` 其实是在表达两种不同语义

它们不只是队列操作，而是在表达 parent 如何理解 child result：

- `Append`
  表示 child 结果是新增素材，parent 还要继续整合
- `Replace`
  表示 child 结果已经改变了当前后续路径，原来的计划应被替换

knowledge/action 更接近前者，summary/critic 更接近后者。

### 2. 先做最小 kind-aware merge，比直接上复杂 planner prompt 更稳

如果一上来就想让模型自由决定所有 merge 细节，系统很容易变得不稳定。

更稳的顺序通常是：

1. 先把 result kind 明确下来
2. 先建立最小而清楚的 kind-aware policy
3. 再逐步增加更细的 planner 自主决策

这次做的就是第 2 步。

## 补充知识

### 1. 当 follow-up 路由不对时，先检查“早期规则是否误吞了 observation path”

这次调试里的真实问题不是 queue merge 没生效，而是：

- `delegate ...` 的初始规则太早匹配了
- 把 `DelegationCompleted` follow-up 重新吸回了初始 delegation route

这种问题在 agent runtime 里很常见：

- 不是后面的 merge 错了
- 而是前面的 route guard 太宽

### 2. 看原始 event log 能快速区分是 planner 错了还是 runtime 错了

这次最关键的定位手段仍然是直接看：

- `PlannerDecisionRecorded`
- `TaskQueueRecorded`

如果 event log 里已经出现：

- `queue_update_action=Append`

那就说明 planner/runtime merge 已经对了；如果没有，问题通常还在更早的 route 阶段。

## 验证

本次验证使用：

```bash
cargo fmt
cargo test -p xagents-brains --lib delegation
cargo test -p xagents-runtime --lib delegation
cargo test
```

关键验证点包括：

- knowledge/action delegation result 会进入 model merge artifact
- knowledge delegation follow-up 会落 `Append`
- summary-style delegation follow-up 仍保留 `Replace`

## 未覆盖项

这次还没有覆盖：

- `ActionResult` 的更深层 JSON schema merge
- planner 基于 payload content 做更复杂 merge 策略
- delegation merge 的跨 session 查询筛选
- 独立 child session 生命周期
