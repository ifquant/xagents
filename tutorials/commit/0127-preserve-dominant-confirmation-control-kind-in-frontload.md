## 背景

前面已经把 `dominant_resume_confirmation_pattern` 推到了协议、runtime、planner 和 replay/query：

- 它不再只是历史数组的派生值
- 系统已经会拿它决定 mixed resumed-confirmation history 该偏向 `HistoryBased` 还是 `LowBudget`

但行为层还有一个不对称点：

- `dominant_resume_confirmation_pattern` 是 `(source, control_kind)` 二元结构
- frontloaded resumed confirmation 真正决策时，却主要只看 `source`

这会带来一个具体问题：

- 如果 dominant pattern 已经明确是
  - `source = LowBudget`
  - `control_kind = ResumedResumeConfirmationFollowUp`
- 那么 planner 在 low-budget frontload 时，还是会把它重新压成
  - `ResumedLowBudgetConfirmationFollowUp`

也就是说，dominant pattern 的 `control_kind` 已经在协议里存在了，但进入 frontloaded 行为层时又丢了一部分精度。

## 主要目标

把 dominant resumed-confirmation pattern 的 `control_kind` 也真正推进成 frontloaded 行为输入：

1. low-budget frontloaded confirmation 不再一律回写成 `ResumedLowBudgetConfirmationFollowUp`
2. 如果 dominant pattern 已经明确是 `ResumedResumeConfirmationFollowUp`，planner artifact 里保留这个 kind
3. runtime 集成层也验证这条 typed control kind 会穿透到最终 decision / artifact

## 改动概览

- 在 `crates/brains/src/lib.rs` 中：
  - planner 现在会额外读取 `dominant_resume_confirmation_pattern.control_kind`
  - 当 dominant source 是 `LowBudget` 且 dominant control kind 是 `ResumedResumeConfirmationFollowUp` 时，frontloaded artifact 会保留这个 kind
  - 不再一律把 low-budget frontloaded confirmation 压成 `ResumedLowBudgetConfirmationFollowUp`
- 在 `crates/brains/src/lib.rs` 测试中：
  - 新增 `planner_route_preserves_dominant_low_budget_control_kind_in_frontloaded_artifact`
- 在 `crates/runtime/src/lib.rs` 测试中：
  - 新增 `planner_frontloaded_resume_confirmation_preserves_dominant_control_kind`
- 在 `README.md` 中：
  - 补充说明 dominant pattern 的 `control_kind` 现在也进入了 frontloaded 行为层

## 关键知识

### 1. `source` 和 `control_kind` 不是冗余字段

`source` 只回答：

- 这条恢复确认主要来自哪类链路

`control_kind` 回答的是：

- 它在控制面上究竟属于哪一种 typed follow-up

对于 low-budget 侧，至少就有两个不同层次：

- `ResumedLowBudgetConfirmationFollowUp`
- `ResumedResumeConfirmationFollowUp`

如果行为层只看 `source`，那这两个 kind 的区别就会被抹掉。

### 2. frontloaded artifact 也属于协议，不只是执行手段

有人会把 frontload 看成 runtime/planner 的内部优化：

- 只是为了少走一轮 planning

但在这个仓里，frontloaded artifact 已经会进入：

- trace
- session memory
- replay/query
- 后续 continuation

所以它不是纯内部实现细节，而是外部可见协议的一部分。既然协议里已经有 typed `control_kind`，前置时就不应该再随手降级。

## 补充知识

### 1. 为什么这次没有改 queue action

这轮修的是“保留 dominant control kind”，不是重新定义 stop/replace 策略。

所以：

- `HistoryBased` 侧仍然保持 `Stop`
- `LowBudget` 侧仍然保持 `Replace`

变化点只是：

- low-budget 分支内部不再把更精细的 `ResumedResumeConfirmationFollowUp` 压平成 `ResumedLowBudgetConfirmationFollowUp`

也就是说，这次提升的是 typed control fidelity，不是新的 queue semantics。

### 2. 这类改动最容易漏掉 runtime 集成层测试

只测 planner 单测还不够，因为很多协议字段在 runtime 里还会再包一层：

- `PlanningArtifact`
- `CoordinatorDecision`
- queue update action

所以这次除了 `brains` 层测试，也专门补了 runtime 集成测试，确认 typed control kind 没在接线处被二次压平。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test
```

重点验证：

- dominant low-budget `control_kind` 在 planner frontload 中被保留
- runtime 经过 planner router 后，最终 artifact / decision 里仍然能看到该 kind
- 既有 resumed confirmation 行为未回归

## 未覆盖项

- 这次没有新增新的 dominant pattern query 维度
- 也没有重新设计 low-budget / history-based 的 `Replace` / `Stop` 策略
- 当前目标只是让 dominant pattern 的 `control_kind` 不再在 frontloaded 行为层被压扁
