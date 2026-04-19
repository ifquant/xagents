## 背景

上一轮已经把 `PlanControlKind` 接进了 `PlanningTraceSummary`、query filter、sort 和 aggregate count，所以我们能回答“某条 trace 属于哪种 control path”以及“有多少条 trace 命中了某种 control kind”。

但还差一步：它还不能进入 `group_by`。这意味着你虽然能按 `plan_control_kind` 过滤，却还不能像按 `path` / `outcome` 一样，把它作为结构化聚合维度来观察整体分布。

## 主要目标

把 `PlanControlKind` 升成正式的 `group-by` 维度，让 `trace-search` 可以直接输出：

- `plan_control_kind:FrontloadedFollowUp`
- `plan_control_kind:DelegationStep`

这类 grouped key，而不是只看平铺的 count map。

## 改动概览

- 在 `crates/session/src/lib.rs` 中：
  - 为 `PlanningTraceGroupBy` 新增 `PlanControlKind`
  - 在 `aggregate_trace_stats(...)` 的 grouped key 生成逻辑里新增
    `plan_control_kind:<name>`
  - 补了一条跨 session 测试，验证 `group_by: [PlanControlKind]` 时 grouped count 能正确输出
- 在 `crates/cli/src/main.rs` 中：
  - `CliTraceGroupBy` 新增 `PlanControlKind`
  - `--group-by plan-control-kind` 会映射到 session 层的 `PlanningTraceGroupBy::PlanControlKind`
- 在 `README.md` 中：
  - 更新 `trace-search` 的 `--group-by` 说明
  - 补充 `plan_control_kind:<name>` 这类 grouped key 示例

## 关键知识

### 1. filter 和 group-by 不是同一件事

很多查询系统里，一个字段能过滤，不代表它能分组。

- filter 解决的是“只看这一类”
- group-by 解决的是“按哪些类分桶看分布”

如果一个控制语义只能过滤，说明它还只是 query 条件；只有它能进入 grouped counts，它才真正变成了分析维度。

### 2. grouped key 要稳定、可读、可直接 grep

这里没有把 grouped key 设计成复杂 JSON，而是继续沿用现有风格：

- `path:<name>`
- `outcome:<name>`
- `plan_control_kind:<name>`

这样做有两个实际好处：

1. CLI 直接打印就能读
2. 后续做文本检索或 shell 管道时，不需要再额外解析嵌套结构

## 补充知识

### 1. 做聚合扩展时，优先补一条“跨 session”测试

group-by 和 aggregate 这类逻辑，最容易在单 session 下看起来没问题，但一到跨 session 搜索就漏统计或者漏归类。这里特意补的是 `search_planning_trace_summaries(...)` 的测试，而不是只测本地 `SessionRecord`，因为真正的用户入口就是跨 session 搜索。

### 2. CLI 的 kebab-case 和 Rust enum 名经常要做显式桥接

代码里是 `PlanControlKind` / `PlanningTraceGroupBy::PlanControlKind`，CLI 暴露给用户时更自然的是 `plan-control-kind`。所以需要在 `ValueEnum` 和 `From<...>` 的桥接层里显式接一下，不要假设内部 enum 名天然就等于外部接口形态。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test
```

重点验证了 `search_supports_plan_control_kind_grouping`，确保 `group_by plan-control-kind` 能正确产出 grouped counts。

## 未覆盖项

- 这次还没有新增 `path|plan_control_kind` 或 `outcome|plan_control_kind` 这种复合 group-by
- 也没有把 `PlanControlKind` 的 grouped 分布进一步接进 runtime policy
- 这次重点是先把 `PlanControlKind` 提升成正式聚合维度，保证 trace-search 分析面和 typed planner protocol 对齐
