# 0280 覆盖 typed tool failure trace 描述

## 背景

0279 给 `ToolFailureObservation` 增加了两个 typed 字段：

- `tool_name`
- `error_kind`

session trace context 已经会把它们展示出来，但还缺一个直接锁住展示格式的测试。没有测试时，后续重构 `describe_planner_observation(...)` 很容易把这些 typed 字段又压回普通错误文案里。

## 本次修改

- 新增 session 单元测试 `planner_observation_description_includes_typed_tool_failure_fields`。
- 测试直接构造 `PlannerObservation::ToolFailure(...)`。
- 断言描述文本包含：
  - `tool=shell`
  - `error_kind=ExecutionFailed`
  - 原始 request

## 设计原则

这次不扩 query/group-by surface。原因是当前字段刚进入 observation contract，先锁住 trace 展示语义更稳。后续如果要做 first-class query，再基于真实 summary 字段扩展，而不是临时从 trace 文案里解析。

## 验证

```bash
cargo test -p xagents-session planner_observation_description_includes_typed_tool_failure_fields
```
