## 背景

上一轮我们已经补上了一个很实用的复合聚合轴：

- `resume_confirmation_source + plan_control_kind`

这已经能直接看出：

- `HistoryBased + ResumedHistoryConfirmationFollowUp`
- `LowBudget + ResumedLowBudgetConfirmationFollowUp`

但如果要继续判断这些模式主要出现在哪类执行路径上，还得再额外去看 `path`。

也就是说，分析 still 需要一层脑内补全：

- source + kind 看得到
- path 也看得到
- 但三者还没有被同一个 grouped key 直接绑定起来

## 主要目标

补上一个三维聚合轴：

1. `path + resume_confirmation_source + plan_control_kind`
2. 直接看 frontloaded confirmation pattern 的执行路径分布
3. 减少 query/aggregate 上的人工组合成本

## 改动概览

- 在 `crates/session/src/lib.rs` 中：
  - `PlanningTraceGroupBy` 新增 `PathResumeConfirmationSourcePlanControlKind`
  - grouped-count 逻辑新增对应 key：
    - `path:<path>|resume_confirmation_source:<source>|plan_control_kind:<kind>`
- 在 `crates/cli/src/main.rs` 中：
  - `CliTraceGroupBy` 新增同名枚举值
  - `trace` / `trace-search` 可直接使用：
    - `--group-by path-resume-confirmation-source-plan-control-kind`
- 补了一条 session 测试：
  - 用两条 frontloaded resumed confirmation traces
  - 直接断言 grouped counts 输出：
    - `path:model|resume_confirmation_source:HistoryBased|plan_control_kind:ResumedHistoryConfirmationFollowUp`
    - `path:model|resume_confirmation_source:LowBudget|plan_control_kind:ResumedLowBudgetConfirmationFollowUp`
- 在 `README.md` 中：
  - 同步说明这条新三维聚合轴

## 关键知识

### 1. 三维组合不是为了“更多维”，而是为了更少脑内拼接

如果一个分析问题天然就包含：

- 执行路径
- confirmation source
- control kind

那把它拆成三次单独查询，只会让人手工拼上下文。

这类三维 grouped key 的意义，不是堆功能，而是把一个原本就真实存在的诊断维度直接显式化。

### 2. `path` 对 confirmation pattern 仍然有解释价值

即使当前 frontloaded resumed confirmation 多数都在 `Model` 路径上，显式把 `path` 带进来仍然有价值，因为它回答的是：

- 这些 confirmation pattern 现在实际上落在哪个执行路径
- 未来如果扩到别的 path，能不能在 aggregate 里第一时间看出来

也就是说，这条维度是为未来的控制路径演进提前留观测面。

## 补充知识

### 1. 这条实现沿用了已有 grouped key 命名风格

仍然是：

- `path:<...>|resume_confirmation_source:<...>|plan_control_kind:<...>`

这样和现有：

- `path|plan_control_kind`
- `path|outcome|plan_control_kind`

保持一致，不会让 aggregate key 体系变得杂乱。

### 2. 这一步建立在前几轮 summary 强化之上

如果没有前面几轮把：

- `resume_confirmation_source`
- `plan_control_kind`

都稳定推进到 `PlanningTraceSummary`

这次根本没法只靠 summary 做这条三维聚合，还得回到底层 event stream 重新拼。

所以这轮本质上是在消费前面已经打好的 summary 基础，而不是单独造新逻辑。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test
```

重点验证：

- 新的 `PathResumeConfirmationSourcePlanControlKind` group-by
- CLI 到 session query 的映射
- frontloaded confirmation pattern 的三维 grouped counts

## 未覆盖项

- 这次还没有继续扩到 `outcome + source + control kind` 这类四维/更多组合
- 也没有把这些 grouped analytics 继续反馈回 policy 层
- 当前重点是先把最接近 frontloaded confirmation pattern 分析需求的三维组合补齐
