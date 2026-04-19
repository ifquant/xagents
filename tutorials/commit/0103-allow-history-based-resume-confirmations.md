# 背景

上一轮已经把 `resume_provenance_history` 接进了恢复态协议：

- `SessionMemoryPacket`
- `PlannerObservation::ResumedInput`
- `PlannerContextPacket`

但当时 runtime 真正利用这组历史的方式还是偏保守：

- 只有在 `remaining_planner_rounds <= 1`
- 并且确认词属于 `status-follow-up confirmation`

才会 direct resume unfinished queue。

这意味着下面这种对话仍然有点生硬：

1. 用户先问一次状态：`what next`
2. 系统给出 memory-based status answer
3. 用户再说一次：`go ahead`
4. 系统在低 budget 下续跑
5. 用户下一轮只回一个 `ok`

如果第五步此时 planner budget 又没那么低，旧逻辑还是可能退回 planner。  
从交互角度看，这不够像已经“进入同一条 continuation 链”的代理系统。

# 主要目标

这次提交的目标是把“恢复确认”再推进一层：

1. 一旦 session 已经命中过一次 `LowBudgetStatusFollowUpConfirmation`
2. 后续弱确认词就不必再绑定“当前必须是最后一轮 planner budget”
3. 而是可以直接按历史 continuation 解释
4. 并且要用新的 provenance 显式区分，不继续冒充 low-budget 分支

# 改动概览

涉及文件：

- `/Users/dev/workspace2/agents_research/xagents/crates/core/src/lib.rs`
- `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`
- `/Users/dev/workspace2/agents_research/xagents/README.md`

核心变化：

- 新增 `ResumeProvenance::HistoryBasedStatusFollowUpConfirmation`
- runtime 的 resumed continuation 策略现在会区分：
  - `LowBudgetStatusFollowUpConfirmation`
  - `HistoryBasedStatusFollowUpConfirmation`
- 当 `resume_provenance_history` 已经表明这条恢复链过去命中过时，即使当前不是低 planner budget，像 `ok` / `好的` / `行` 这样的弱确认词也可以直接续跑 unfinished queue

# 关键知识

## 1. “低预算触发”和“历史确认触发”是两种不同控制语义

它们表面上看都在做同一件事：direct resume unfinished queue。  
但本质不同：

- `LowBudgetStatusFollowUpConfirmation`
  - 重点是：现在预算很紧，别浪费 planner
- `HistoryBasedStatusFollowUpConfirmation`
  - 重点是：这条 conversation pattern 已经成立，别再重复解释

如果继续把第二种情况也记成 low-budget provenance，trace 和后续策略都会失真。

## 2. provenance 一旦进入控制路径，就最好保持“原因可追溯”

这轮没有只写一条新的 `if`，而是把原因保存在显式 provenance 里。  
这样后面不管是：

- trace detail
- query/filter
- compaction memory
- planner policy

都能区分“为什么这次是 direct resume”。

# 补充知识

## 补充 1：会话代理里的“模式确认”很重要

很多恢复交互并不是靠单条 prompt 理解，而是靠一个逐渐建立起来的模式：

- 先问状态
- 再确认继续
- 再给更短、更弱的确认词

如果系统每次都只看当前这一句，就会不断退回重解释路径。  
把这类模式积累成 history signal，通常比继续堆 prompt 规则更稳。

## 补充 2：同一个 direct resume 动作也值得拆 provenance

初看会觉得：

- 都是 `QueueUpdateAction::Resume`
- 为什么还要继续拆 provenance

原因是行为一样，不代表策略原因一样。  
如果后面要评估 heuristic 命中率、误判率、或者继续收紧 planner budget policy，`Resume` 本身太粗，必须保留 provenance。

# 验证

本次使用了这些验证：

```bash
cargo test -p xagents-runtime --lib history_based_status_confirmation_can_resume_without_low_budget -- --nocapture
cargo test -p xagents-runtime --lib low_budget_status_follow_up_confirmation_resumes_queue_directly -- --nocapture
cargo test -p xagents-runtime --lib weak_status_confirmation_requires_resume_provenance_history -- --nocapture
cargo fmt
cargo test
```

# 未覆盖项

这次还没有继续做：

- 还没有把 `HistoryBasedStatusFollowUpConfirmation` 单独接进 trace-search 过滤
- 还没有按 provenance history 的分布自动调节 planner frontload 策略
- 还没有把这类“确认继续模式”推广到 preplanned wrap-up 的历史策略里
