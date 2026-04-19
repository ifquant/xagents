## 背景

上一轮已经补上了这条三维聚合轴：

- `path + resume_confirmation_source + plan_control_kind`

这样可以直接看 frontloaded confirmation pattern 落在哪个执行路径上。

但如果想继续回答另一个很实际的问题：

- 这些 confirmation pattern 最后通常收敛成什么 outcome

还是要再手工把 `outcome` 拼回去。

也就是说：

- path 维度已经进来了
- outcome 维度还没有和 source/kind 形成同一个 grouped key

## 主要目标

补上另一条三维聚合轴：

1. `outcome + resume_confirmation_source + plan_control_kind`
2. 直接观察 frontloaded confirmation pattern 的结果分布
3. 减少 aggregate 上对 outcome 的脑内 join

## 改动概览

- 在 `crates/session/src/lib.rs` 中：
  - `PlanningTraceGroupBy` 新增 `OutcomeResumeConfirmationSourcePlanControlKind`
  - grouped-count 逻辑新增 key：
    - `outcome:<outcome>|resume_confirmation_source:<source>|plan_control_kind:<kind>`
- 在 `crates/cli/src/main.rs` 中：
  - `CliTraceGroupBy` 新增同名枚举值
  - `trace` / `trace-search` 可直接使用：
    - `--group-by outcome-resume-confirmation-source-plan-control-kind`
- 补了一条 session 测试：
  - 用两条 frontloaded resumed confirmation traces
  - 让它们都落成 `message_merged`
  - 直接断言 grouped counts 输出：
    - `outcome:message_merged|resume_confirmation_source:HistoryBased|plan_control_kind:ResumedHistoryConfirmationFollowUp`
    - `outcome:message_merged|resume_confirmation_source:LowBudget|plan_control_kind:ResumedLowBudgetConfirmationFollowUp`
- 在 `README.md` 中：
  - 同步说明这条新的 outcome-based 三维聚合轴

## 关键知识

### 1. `path` 和 `outcome` 都重要，但它们回答的是不同问题

`path + source + kind` 关注的是：

- 这种 confirmation pattern 主要走哪类执行路径

`outcome + source + kind` 关注的是：

- 这种 confirmation pattern 最后主要收敛成什么结果

两者不是替代关系，而是并行观察面。

### 2. 对 frontloaded confirmation 来说，`outcome` 维度尤其重要

因为 frontloaded path 本质上是在做：

- “把确认收尾提前打包”

那么它最终是：

- `message_merged`
- `tool_failed`
- 还是别的结果

就天然会影响你判断这条 confirmation 策略是不是稳定、有价值。

## 补充知识

### 1. 这次测试故意把两个 trace 都收敛成同一个 outcome

这样断言的是：

- 在同样 outcome 下
- 不同 confirmation source / control kind 仍然能被区分开

它锁的是 grouped key 的区分能力，而不是 path 或 outcome 本身是否不同。

### 2. grouped key 继续沿用同一命名体系

这里仍然使用：

- `outcome:<...>|resume_confirmation_source:<...>|plan_control_kind:<...>`

和前面的：

- `path:<...>|resume_confirmation_source:<...>|plan_control_kind:<...>`

保持完全一致，这样 CLI 输出和后续 compare-window delta 都更容易读。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test
```

重点验证：

- 新的 `OutcomeResumeConfirmationSourcePlanControlKind` group-by
- CLI 到 session query 的映射
- frontloaded confirmation pattern 的 outcome-based grouped counts

## 未覆盖项

- 这次还没有继续扩到四维组合，例如 `path + outcome + source + kind`
- 也没有把 grouped outcome analytics 回流给 runtime/planner policy
- 当前重点是先把 frontloaded confirmation pattern 的“结果分布”也提升成一等聚合面
