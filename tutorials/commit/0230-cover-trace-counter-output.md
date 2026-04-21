# 0230 覆盖 trace counter 输出行

## 背景

单条 trace summary 的最后一组直接输出是 numeric counter：

- `trace_planner_rounds_consumed`
- `trace_non_consuming_resumed`
- `trace_status_answers`
- `trace_resumed_appends`
- `trace_events`
- `trace_last_updated_at_ns`

这些字段和 aggregate 统计里的 total / traces 输出互相对应，是单条 trace 明细里判断 planner 消耗、恢复行为和更新时间的基础。

## 本次修改

- 新增 `trace_counter_lines(...)`
- `print_trace_summary(...)` 通过 helper 打印 numeric counter 行
- 新增单测锁住 6 条 counter 输出顺序和 key 名

## 取舍

这次只覆盖单条 trace summary 的 counter 行，不改 `print_trace(...)` 里的原始 event/node dump。后者是另一种更底层的 trace record 输出，应该单独处理。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli trace_counter
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
