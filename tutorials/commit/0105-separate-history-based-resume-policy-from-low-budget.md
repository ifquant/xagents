# 背景

前一轮已经把恢复确认拆成了两类 provenance：

- `LowBudgetStatusFollowUpConfirmation`
- `HistoryBasedStatusFollowUpConfirmation`

这两类表面上都在做 direct resume，但原因不同：

- 前者表示：当前 planner budget 很紧，所以别再浪费一轮解释
- 后者表示：这条 `status-check -> confirmation -> resume` 交互链已经在 session 里证明过了

问题在于，上一轮 runtime 虽然已经能在“非低预算”场景落 `HistoryBasedStatusFollowUpConfirmation`，但当当前 budget 仍然很低时，后续弱确认词还是可能继续被记成 `LowBudgetStatusFollowUpConfirmation`。  
这会让 trace 和 policy 混淆：

- 到底这是第一次因为预算紧触发
- 还是已经进入了“历史型确认链”阶段

这一步就是把这两类原因彻底分开。

# 主要目标

1. 一旦 session 已经进入 `HistoryBasedStatusFollowUpConfirmation` 阶段，后续弱确认词优先继续记成 history-based provenance
2. 不再因为“当前刚好也低预算”就退回 low-budget provenance
3. built-in planner 在 fallback 路径里也要理解这件事：history-based 确认在最后一轮 budget 下，应该直接前置为收尾型 follow-up artifact

# 改动概览

涉及文件：

- `/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs`
- `/Users/dev/workspace2/agents_research/xagents/crates/brains/src/lib.rs`
- `/Users/dev/workspace2/agents_research/xagents/README.md`

核心变化：

- runtime 现在先计算：
  - `confirmation_request`
  - `has_low_budget_status_resume_history`
  - `has_history_based_status_resume_history`
- 只要已经存在 low-budget 或 history-based 的确认历史，就进入 `history_based_status_resume_confirmation`
- `low_budget_status_resume_confirmation` 只负责“第一次因为预算紧触发”的情况
- built-in planner 也同步拆开：
  - 低预算历史确认：继续返回普通 `resumed-resume-confirmation-follow-up`
  - history-based 历史确认：在低 budget 下直接返回 `resumed-history-confirmation-follow-up` frontloaded artifact

# 关键知识

## 1. provenance 不是标签装饰，而是控制面状态

如果两个 provenance 会驱动不同的后续策略，它们就不能只在 trace 上分开，runtime 自己也必须按它们分支。  
否则你虽然在日志里写了两个名字，真正执行时还是在走同一条分支。

这次就是把“名字不同但策略还没真正分开”的状态收紧成“名字和策略都分开”。

## 2. 第一次 low-budget 触发，和之后 history-based 延续，应该看成两个阶段

更准确的理解是：

1. 第一阶段：预算紧，所以需要 shortcut
2. 第二阶段：shortcut 已经证明有效，所以变成 session 内部稳定模式

进入第二阶段后，再继续把事件记成第一阶段的 provenance，就会把 session 行为误读成“每次都是 budget 压出来的”，而不是“这个 continuation pattern 已经建立”。

# 补充知识

## 补充 1：状态机设计里，“升级后不回退”通常比“每次重新判断”更稳

这轮本质上是在做一个很轻的状态升级：

- 有了初次 low-budget 确认后
- 后续进入 history-based 阶段
- 同类型事件优先沿用 history-based provenance

这种“升级后不轻易回退”的策略，通常比每次都重新只看当前局部条件更稳定。

## 补充 2：fallback planner 路径也要和 runtime 主路径对齐

有些策略只在 runtime heuristic 路径里生效，planner fallback 却还是旧逻辑。  
久而久之就会出现：

- heuristic 开着时是一套行为
- heuristic 关掉时是另一套行为

这次专门补了 planner 侧的 history-based frontload，就是为了避免这类分叉。

# 验证

本次使用了这些验证：

```bash
cargo test -p xagents-runtime --lib history_based_status_confirmation_can_resume_without_low_budget -- --nocapture
cargo test -p xagents-runtime --lib history_based_status_confirmation_takes_precedence_over_low_budget_branch -- --nocapture
cargo test -p xagents-runtime --lib weak_status_confirmation_requires_resume_provenance_history -- --nocapture
cargo test -p xagents-brains --lib planner_route_frontloads_history_based_weak_resumed_confirmation_when_budget_is_low -- --nocapture
cargo fmt
cargo test
```

# 未覆盖项

这次还没有继续做：

- 还没有把 `confirmation_source` 单独暴露到 trace summary
- 还没有按 `HistoryBasedStatusFollowUpConfirmation` 单独做 aggregate/policy 指标
- 还没有把这种“阶段升级”逻辑推广到 `LowBudgetPreplannedWrapUp` 类 resumed continuation
