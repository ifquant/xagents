# 0281 记录 typed tool failure observation 边界

## 背景

0279 和 0280 已经把工具失败 observation 的 typed 字段落到协议和 trace 描述里：

- `tool_name`
- `error_kind`

README 里原先只列出了 `ToolCallFailed` 事件，没有说明 control-path replanning 时 `ToolFailureObservation` 也会保留这两个字段。这样后来读文档的人容易误以为只能从 `error_message` 字符串里判断错误类型。

## 本次修改

- README 的 planning trace 段落补充 typed failure metadata 说明。
- 明确旧事件缺字段时仍按 `None` 兼容解析。
- 明确 trace summary 仍保持轻量，不把 `Validation` / `ExecutionFailed` / `Timeout` 展开成新的 summary 维度。

## 为什么不直接扩 summary query

这轮先不新增 `PlanningTraceSummary` 字段。原因是 summary 是轻量索引，已经承载了大量 resume / stop-aware 维度；tool failure 的 typed 细节目前更适合保留在 trace detail replay 和 planner context 里。

如果后续确实需要跨 session 统计 `error_kind`，再单独提升为 summary/query/group-by 字段，而不是从 README 或 trace 文案里反推。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-session planner_observation_description_includes_typed_tool_failure_fields
```
