# 0231 覆盖 raw trace header 输出行

## 背景

前几轮覆盖的是 `trace-search` / trace summary 的高层输出。`xagents-cli trace <id>` 还会打印更底层的 raw trace record：

- `trace_id`
- `events`
- `nodes`

这些 header 行用于快速判断 trace 里有多少原始事件，以及转换后有多少 trace node。

## 本次修改

- 新增 `raw_trace_header_lines(...)`
- `print_trace(...)` 通过 helper 打印 raw trace header
- 新增单测锁住 `trace_id`、`events`、`nodes` 三行输出顺序

## 取舍

这次只覆盖 raw trace header，不覆盖每个 node 的 kind / event / summary。node 输出是重复结构，下一步可以单独处理。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli raw_trace_header
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
