## 背景

前几轮我们已经把 resumed confirmation 的控制语义拆成了：

- `resume_confirmation_source_history`
- `plan_control_kind_history`
- `PlanControlMetadata.confirmation_source`
- `PlanControlMetadata.status_answer_count`

但还有一个不一致点：

- 非 frontloaded 的 resumed confirmation decision 已经会显式带这些 typed 字段
- low-budget frontloaded 的 control follow-up artifact 却还只保留了 `kind` 和 `frontloaded`

这会让同一类恢复确认，在“前置执行”和“普通 decision”两条路径上带出来的信息强度不一致。

## 主要目标

把 frontloaded resumed confirmation artifact 也收口到同样的 typed 协议强度：

1. frontloaded artifact 显式带 `confirmation_source`
2. frontloaded artifact 显式带 `status_answer_count`
3. 让前置型 control artifact 不再弱于非前置型 resumed confirmation decision

## 改动概览

- 在 `crates/brains/src/lib.rs` 中：
  - 扩展 `serialize_frontloaded_control_follow_up_artifact(...)`
  - 新增参数：
    - `confirmation_source: Option<ResumeConfirmationSource>`
    - `status_answer_count: Option<usize>`
  - 在 weak resumed confirmation 的 low-budget frontload 分支里：
    - history-based frontload 现在显式写 `HistoryBased`
    - low-budget frontload 现在显式写 `LowBudget`
    - 两条分支都会带当前 `prior_status_answers`
  - `PlanControlMetadata` 和 payload 都同步写入这两条信息
- 在测试中：
  - `planner_route_frontloads_history_based_weak_resumed_confirmation_when_budget_is_low`
  - `planner_route_frontloads_low_budget_weak_resumed_confirmation_when_budget_is_low`
  现在都会断言：
  - `confirmation_source`
  - `status_answer_count`
- 在 `README.md` 中：
  - 同步说明 frontloaded resumed confirmation artifact 也开始保留完整确认上下文

## 关键知识

### 1. 前置型 artifact 不能比普通 decision 更“哑”

如果一个系统里：

- 普通 decision 是 typed 的
- 但 frontloaded artifact 又退回成半结构化

那运行一段时间以后，memory / trace / replay 就会出现一种奇怪现象：

- 同样是 resumed confirmation
- 只是因为其中一条碰上 low budget 被 frontload
- 它留下来的上下文反而更弱

这会让后续的 history reconstruction 和 query 对齐都变得更难解释。

### 2. `status_answer_count` 不是只有普通 decision 才需要

low-budget frontload 本质上是在“最后一轮 planner budget”里提前把确认收尾打包掉。

但它仍然属于 resumed confirmation 链的一部分，所以：

- 它前面已经答过几次状态问题

这条上下文仍然是重要的。否则 frontloaded path 在协议层就失去了“这是状态答复后继续确认”的痕迹。

## 补充知识

### 1. payload 可以继续保留，但不该再承担唯一语义责任

这次仍然把 `confirmation_source` 和 `status_answer_count` 同步写进 payload，不是因为 payload 还应该当主协议，而是为了：

- 保留兼容性
- 让旧观察工具也能看见这条信息

真正重要的是：typed `PlanControlMetadata` 现在也同步携带它们。

### 2. 这一步会让后面的 memory/query 收口更便宜

一旦 frontloaded artifact 自己也携带完整上下文，后面如果继续做：

- memory reconstruction
- trace summary
- grouped analytics

就不必再为了 frontloaded path 单独补特殊推断。

协议先对齐，后续收口成本会明显下降。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-brains --lib
cargo test
```

重点验证：

- history-based low-budget frontload 的 typed confirmation metadata
- low-budget source frontload 的 typed confirmation metadata
- frontloaded resumed confirmation artifact 现在不会丢掉 `status_answer_count`

## 未覆盖项

- 这次还没有把 frontloaded artifact 的新上下文进一步做成 query/aggregate 维度
- 也没有改变 runtime 的 frontload / stop / replace 策略，只是让它们携带的协议信息更完整
- 当前重点是先确保 frontloaded resumed confirmation path 不再弱于普通 resumed confirmation decision
