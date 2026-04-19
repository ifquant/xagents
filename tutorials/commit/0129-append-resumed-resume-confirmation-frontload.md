## 背景

上一轮已经把 low-budget 侧两个 resumed confirmation kind 的 frontloaded `follow_up_goal` 分开了：

- `ResumedLowBudgetConfirmationFollowUp`
- `ResumedResumeConfirmationFollowUp`

其中后者已经明确写成：

- `finish the resumed confirmation flow while preserving continuation context`

但行为层还有最后一个不一致：

- goal 在说“保留 continuation context”
- queue action 却还和基础 low-budget 分支一样，都是 `Replace`

这就会导致一个语义冲突：

- 文案说要保留上下文
- 实际队列动作却还是覆盖当前 queue

## 主要目标

把 `ResumedResumeConfirmationFollowUp` 的 frontloaded queue action 也和基础 low-budget 分支拉开：

1. 基础 `ResumedLowBudgetConfirmationFollowUp` 继续使用 `Replace`
2. `ResumedResumeConfirmationFollowUp` 改为 `Append`
3. planner/runtime 测试锁住这条差异

## 改动概览

- 在 `crates/brains/src/lib.rs` 中：
  - low-budget frontloaded 分支现在同时决定：
    - `control_kind`
    - `follow_up_goal`
    - `queue_update_action`
  - `ResumedResumeConfirmationFollowUp` 现在使用：
    - `QueueUpdateAction::Append`
  - `ResumedLowBudgetConfirmationFollowUp` 仍然使用：
    - `QueueUpdateAction::Replace`
- 在 `crates/brains/src/lib.rs` 测试中：
  - 扩充 `planner_route_preserves_dominant_low_budget_control_kind_in_frontloaded_artifact`
  - 现在断言该分支最终是 `Append`
- 在 `crates/runtime/src/lib.rs` 测试中：
  - 扩充 `planner_frontloaded_resume_confirmation_preserves_dominant_control_kind`
  - 断言 runtime 最终 decision 也拿到了 `Append`
- 在 `README.md` 中：
  - 补充说明这条 continuation-preserving 分支现在连 queue action 也已经和基础 low-budget 分支分开

## 关键知识

### 1. `Append` 和 `Replace` 的差别，不只是队列操作，而是 continuation 承诺

`Replace` 的语义是：

- 先把新 artifact 作为当前主队列
- 旧 queue 被覆盖

`Append` 的语义是：

- 把新的 follow-up 接到现有工作链上
- 保留当前 continuation 上下文

既然 `ResumedResumeConfirmationFollowUp` 已经强调：

- `while preserving continuation context`

那它继续使用 `Replace` 就会让协议和行为互相打架。

### 2. 这一步才让“preserving continuation context”变成真实控制语义

之前只是：

- kind 更细
- follow-up goal 更细

但真正决定队列如何续下去的还是 `queue_update_action`。

所以这轮不是装饰性重命名，而是把 continuation 语义推进到了 coordinator 真正会执行的动作层。

## 补充知识

### 1. 不是所有更细的 kind 都需要立刻改 queue action

这里只改了：

- `ResumedResumeConfirmationFollowUp`

没有改基础 low-budget 分支，是因为它的语义仍然更像：

- planner budget 很低
- 先把确认式收尾做完

这时继续用 `Replace` 仍然合理。

真正需要 `Append` 的，是那个已经明确承诺“保留 continuation context”的分支。

### 2. 这类变更必须测 runtime，不然很容易只停在 planner artifact

很多时候 planner 单测会证明：

- artifact 里写的是 `Append`

但如果 runtime 在后面又有默认回退：

- `.unwrap_or(QueueUpdateAction::Replace)`

就可能把语义重新压回去。

所以这轮必须同时测 planner 和 runtime，才能确认 `Append` 真穿透到了最终 decision。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-brains --lib
cargo test -p xagents-runtime --lib
cargo test
```

重点验证：

- `ResumedResumeConfirmationFollowUp` 的 frontloaded artifact 使用 `Append`
- runtime 最终 decision 也保留 `Append`
- 基础 low-budget 分支仍保持 `Replace`

## 未覆盖项

- 这次没有改 history-based 分支的 `Stop`
- 也没有继续扩 query / aggregate 维度
- 当前目标只是让 continuation-preserving 的 resumed confirmation 分支，在 queue action 层也真正体现“保留上下文”
