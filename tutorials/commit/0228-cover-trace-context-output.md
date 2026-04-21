# 0228 覆盖 trace context 输出行

## 背景

上一轮覆盖了 trace summary 的 identity 行。这次继续覆盖相邻的上下文字段：

- `trace_path`
- `trace_plan_control_kind`
- `trace_instruction`
- `trace_outcome`
- `trace_stop_aware_outcome`

这些字段决定单条 trace 在 CLI 明细里如何解释执行路径、control artifact 和收尾结果。

## 本次修改

- 新增 `trace_context_lines(...)`
- `print_trace_summary(...)` 通过 helper 打印 path / control kind / instruction / outcome
- 新增单测覆盖普通 outcome 的输出顺序
- 新增单测覆盖 stop-aware outcome 会额外打印 `trace_stop_aware_outcome`

## 取舍

这次不覆盖 resume provenance / stop reason 等恢复信号。它们语义更集中，下一步可以作为独立 trace resume signal 输出切片处理。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli trace_context
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
