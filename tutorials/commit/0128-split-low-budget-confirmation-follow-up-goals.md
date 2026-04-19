## 背景

上一轮已经把 `dominant_resume_confirmation_pattern` 的 `control_kind` 真正推进到了 frontloaded 行为层。

也就是说，系统已经不会再把：

- `ResumedResumeConfirmationFollowUp`

一律压回：

- `ResumedLowBudgetConfirmationFollowUp`

但还有一个残留问题：

- kind 虽然分开了
- frontloaded 的 `follow_up_goal` 却还是同一句 `"finish the resumed confirmation flow"`

这会让两个 typed control kind 在行为解释上仍然太像：

- 协议层已经分成两个 kind
- 但执行意图文字还没有同步分化

## 主要目标

把 low-budget 侧两个 resumed confirmation kind 的 frontloaded 语义再分开一层：

1. `ResumedResumeConfirmationFollowUp` 使用更明确的 continuation-preserving goal
2. `ResumedLowBudgetConfirmationFollowUp` 继续保留通用 low-budget 收尾 goal
3. planner/runtime 测试锁住这条差异

## 改动概览

- 在 `crates/brains/src/lib.rs` 中：
  - low-budget frontloaded 分支现在同时决定：
    - `control_kind`
    - `follow_up_goal`
  - 如果 dominant kind 是 `ResumedResumeConfirmationFollowUp`，则使用：
    - `finish the resumed confirmation flow while preserving continuation context`
  - 否则继续使用：
    - `finish the resumed confirmation flow`
- 在 `crates/brains/src/lib.rs` 测试中：
  - 扩充 `planner_route_preserves_dominant_low_budget_control_kind_in_frontloaded_artifact`
  - 现在不仅断言保留了 typed kind，也断言 follow-up instruction 里带了 continuation-preserving goal
- 在 `crates/runtime/src/lib.rs` 测试中：
  - 扩充 `planner_frontloaded_resume_confirmation_preserves_dominant_control_kind`
  - 同时验证 runtime 侧最终拿到的 planner artifact 里也保留了这条 goal 文案
- 在 `README.md` 中：
  - 补充说明 low-budget 两个 typed control kind 现在连 frontloaded follow-up goal 也已经分化

## 关键知识

### 1. kind 分开但 goal 不分开，控制语义还是会发虚

如果两个 typed control kind 最终都只导向同一句 follow-up goal，那从执行语义上看，它们仍然非常接近：

- trace 看起来分开了
- planner protocol 也分开了
- 但真正让 worker/model 执行的收尾 instruction 还是一样

这会让 typed control kind 变成“只在元数据里分化”，却没有完全进入执行意图层。

### 2. `ResumedResumeConfirmationFollowUp` 的重点是 continuation，不只是 low-budget

`ResumedLowBudgetConfirmationFollowUp` 更像：

- planner 轮次不够了
- 先把当前确认式收尾做完

而 `ResumedResumeConfirmationFollowUp` 更像：

- 用户是在确认“按刚才那条 continuation 继续”
- 所以收尾时要更明确地保留 continuation context

这就是为什么这次不是简单换个措辞，而是把 goal 文字直接写成：

- `while preserving continuation context`

## 补充知识

### 1. 行为语义的分化，很多时候先体现在 follow-up goal，而不是 queue action

并不是每次想让两条 control path 更不一样，都要立刻改：

- `Replace`
- `Stop`
- `Resume`

有时候先把 follow-up goal 说清楚，就已经能让：

- planner artifact
- worker/model 执行意图
- trace 解释

同步变得更清楚。

这次就是这种情况。

### 2. 测试最好同时看 kind 和 instruction

如果只断言 `control.kind`，很容易出现：

- 元数据分开了
- 实际执行 instruction 还是旧文本

所以这轮测试有意同时检查：

- `control.kind`
- queue 第二步的 instruction 文本

这比只测协议字段更稳。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test
```

重点验证：

- `ResumedResumeConfirmationFollowUp` 的 frontloaded goal 已经区别于基础 low-budget 分支
- planner/runtime 两侧都保留了这条差异
- 既有 resumed confirmation 行为没有回归

## 未覆盖项

- 这次没有改 `Replace` / `Stop` / `Resume` 的 queue action 语义
- 也没有再引入新的 dominant pattern query 维度
- 当前目标只是把 low-budget 侧两个 typed confirmation kind 的执行意图继续拉开，而不是扩出新的 policy 分支
