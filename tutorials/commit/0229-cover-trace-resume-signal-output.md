# 0229 覆盖 trace resume signal 输出行

## 背景

单条 trace summary 里，恢复相关的 typed signal 仍然直接写在 `print_trace_summary(...)` 中：

- `trace_resume_provenance`
- `trace_resume_confirmation_source`
- `trace_resume_stop_reason`
- `trace_dominant_resume_stop_reason`
- `trace_dominant_resume_confirmation_source`
- `trace_dominant_resume_confirmation_control_kind`

这些字段和前面已经覆盖的 aggregate typed map 是同一条 resumed / stop-aware 分析主线，只是展示在单条 trace 明细里。

## 本次修改

- 新增 `trace_resume_signal_lines(...)`
- `print_trace_summary(...)` 通过 helper 打印恢复相关 typed signal
- 新增单测覆盖所有 signal 都存在时的输出顺序
- 新增单测覆盖 signal 都缺失时不输出任何行

## 取舍

这次不处理 numeric counter 行，例如 `trace_planner_rounds_consumed` 和 `trace_status_answers`。它们是另一组稳定输出，适合单独提交。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli trace_resume_signal
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
