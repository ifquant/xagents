## 背景

前一轮改动里，`PlanDecision` 已经把很多 control-path 语义从 `decision.payload` 提升到了 typed `control` 元数据里，比如 `FrontloadedFollowUp`、`DelegationStep`、`ResumedStatusFollowUp`。但当时这些信息主要只能在 trace detail 里看到，想批量分析某类控制路径，还是得一条条展开 trace。

这会带来一个实际问题：协议已经是强类型了，但 query 和 aggregate 还停留在“半人工排查”阶段，控制语义没有真正进入搜索主路径。

## 主要目标

这次提交把 `PlanControlKind` 接进 trace summary、query、aggregate 和 CLI，让它成为 session 层的一等筛选维度。

具体目标有三条：

1. `PlanningTraceSummary` 直接保存 `plan_control_kind`
2. `trace` / `trace-search` 支持按 `plan_control_kind` 过滤和排序
3. aggregate / comparison 直接输出 `plan_control_kind` 分布与 delta

## 改动概览

- 在 `crates/session/src/lib.rs` 里扩展了：
  - `PlanningTraceSummary.plan_control_kind`
  - `PlanningTraceQuery.plan_control_kind`
  - `PlanningTraceSort::PlanControlKind`
  - `PlanningTraceAggregateStats.plan_control_kind_counts`
  - `PlanningTraceAggregateComparison.plan_control_kind_deltas`
- summary 构建逻辑现在会从 `ExecutionEvent::PlannerDecisionRecorded.decision.control.kind` 回放出 trace 的 `plan_control_kind`
- query 匹配逻辑新增了 `plan_control_kind` 过滤
- 排序逻辑新增了 `PlanControlKind` 排序分支
- aggregate / compare 逻辑会统计各类 `PlanControlKind` 的数量和增减变化
- `crates/cli/src/main.rs` 现在支持：
  - `--plan-control-kind`
  - `--sort plan-control-kind`
  - 输出 `trace_plan_control_kind=...`
  - 输出 `stats_plan_control_kind_*`
  - 输出 `baseline_stats_plan_control_kind_*`
  - 输出 `delta_plan_control_kind_*`
- README 同步说明：`PlanControlKind` 不只是 detail 可见，而是正式进入 `trace-search` 查询主路径

## 关键知识

### 1. 为什么要把控制语义放进 summary，而不是只保留在 event detail

因为 summary 是 query 和 aggregate 的输入层。如果一个字段只存在于 event detail：

- 你能“看见”它
- 但你不能“批量筛”

当你要回答“最近多少 trace 是 `FrontloadedFollowUp`”这种问题时，detail-only 数据结构是不够的，必须把它提升到 summary 层。

### 2. 为什么 `plan_control_kind` 应该来自 typed `decision.control`

之前很多控制路径靠 `payload.kind` 里的字符串约定工作。这种方案的问题是：

- 容易漂移
- 测试会绑死 JSON 字段名
- session/query 层会被迫重复字符串解析

现在 summary 直接读 `decision.control.kind`，query 读 summary 字段，CLI 读 aggregate 结果，链路就统一成了：

`planner protocol -> session summary -> query/aggregate -> CLI`

而不是：

`payload JSON -> 局部字符串解析 -> 人工推断`

## 补充知识

### 1. Rust 里给历史索引补字段时，`#[serde(default)]` 很重要

`PlanningTraceSummary` 是会落盘的。如果你给这个结构新增字段，但旧索引文件里没有该字段，反序列化就可能失败。给新字段加 `#[serde(default)]`，旧数据就会自动补默认值，比如这里的 `None`。

### 2. trace query 的“过滤”和“聚合”是两层问题

很多人做 query 时只想到过滤条件，但如果这个字段进了统计面，它通常还应该同步进入：

- summary
- query matcher
- sort
- aggregate stats
- comparison delta
- CLI 输出

少接一层，最后用户就会在某个入口看到“这个字段好像存在”，但一到另一个入口又消失。

## 验证

本次提交执行了：

```bash
cargo fmt
cargo test -p xagents-session --lib
cargo test
```

其中额外补了一个明确的 session 测试，验证 `plan_control_kind` 可以被过滤并按对应排序返回。

## 未覆盖项

- 这次还没有把 `PlanControlKind` 继续提升成独立的 group-by 维度
- 也没有把它进一步接进 runtime policy，让 runtime 根据历史 control kind 分布调整行为
- 旧的 payload 兼容路径仍然保留着，这次重点是让 typed control 进入 summary/query 主路径，而不是一次性删掉所有过渡逻辑
