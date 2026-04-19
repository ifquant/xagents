## 背景

上一轮已经把 `PlanControlKind` 提升成了单独的 `group-by` 维度，所以我们能直接看出一批 trace 里各类 control path 的分布。

但单独分桶还不够。实际分析时，更常见的问题不是“有多少 `FrontloadedFollowUp`”，而是：

- 哪种 `path` 最常伴随 `FrontloadedFollowUp`
- 哪种 `outcome` 最常伴随 `DelegationStep`

也就是，控制语义要和执行路径、结果一起看，才有真正的诊断价值。

## 主要目标

把 `PlanControlKind` 从单独分组继续推进到复合分组，先补两条最实用的分析轴：

1. `path + plan_control_kind`
2. `outcome + plan_control_kind`

## 改动概览

- 在 `crates/session/src/lib.rs` 中：
  - 为 `PlanningTraceGroupBy` 新增
    - `PathPlanControlKind`
    - `OutcomePlanControlKind`
  - 在 grouped key 生成逻辑里新增：
    - `path:<name>|plan_control_kind:<name>`
    - `outcome:<name>|plan_control_kind:<name>`
  - 新增跨 session 测试，验证这两类 composite group key 会被正确统计
- 在 `crates/cli/src/main.rs` 中：
  - `CliTraceGroupBy` 新增
    - `PathPlanControlKind`
    - `OutcomePlanControlKind`
  - CLI 现在支持：
    - `--group-by path-plan-control-kind`
    - `--group-by outcome-plan-control-kind`
- 在 `README.md` 中：
  - 更新 `--group-by` 说明
  - 增加复合 grouped key 的示例

## 关键知识

### 1. 单维分组和复合分组回答的是不同问题

单维分组回答的是：

- “有哪些 control kind”
- “各自多少”

复合分组回答的是：

- “哪种 path 更容易触发哪种 control kind”
- “哪种 outcome 最常和哪种 control kind 一起出现”

前者是库存统计，后者才更接近诊断分析。

### 2. grouped key 设计要延续既有命名风格

这里没有新引入额外结构，而是继续复用现有 grouped key 风格：

- `path:<name>|outcome:<name>`
- `path:<name>|plan_control_kind:<name>`
- `outcome:<name>|plan_control_kind:<name>`

这样做的好处是：

- 现有 CLI 输出格式不用重写
- 旧的 grep / log 分析方式仍然能直接用
- 用户看到 key 就能立刻理解分组维度

## 补充知识

### 1. 复合分组测试最好同时覆盖 summary 来源和 outcome 来源

这次测试不是只 append 一条 planner decision，而是故意补了：

- 一条 `MessageMerged`
- 一条 `ToolCallFailed`

这样 `outcome + plan_control_kind` 才是真正从 trace summary 回放出来的真实组合，而不是只验证字符串拼接函数本身。

### 2. CLI enum 里增加复合维度时，名字要优先考虑 shell 可读性

内部 enum 可以叫 `PathPlanControlKind`，但 CLI 上更适合 `path-plan-control-kind`。这种 kebab-case 命名虽然长一点，但在命令行里非常直接，用户不会把它误解成多个独立 flag。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test
```

重点验证了 `search_supports_composite_plan_control_kind_grouping`，确保两条复合分组轴都能正确产出 grouped counts。

## 未覆盖项

- 这次还没有继续扩展到三维组合，比如 `path|outcome|plan_control_kind`
- 也没有把这些复合 grouped 分布进一步接进 runtime policy
- 当前重点是先把 `PlanControlKind` 和已有最关键的两条分析轴接起来，让 query 层具备真正可用的诊断结构
