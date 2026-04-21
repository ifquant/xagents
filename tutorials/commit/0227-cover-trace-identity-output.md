# 0227 覆盖 trace identity 输出行

## 背景

上一轮已经把 `trace-search` aggregate 输出里的统计行基本收完。单条 trace summary 仍然有一批直接 `println!`，其中最基础的是 identity 行：

- `trace_id`
- `trace_request`

这些行出现在 `trace` 和 `trace-search` 的明细输出里，是读者定位具体 trace 的入口。

## 本次修改

- 新增 `trace_identity_lines(...)`
- `print_trace_summary(...)` 通过 helper 打印 `trace_id` 和可选 `trace_request`
- 新增单测覆盖 request 存在时的输出顺序
- 新增单测覆盖 request 缺失时只输出 `trace_id`

## 取舍

这次只覆盖 identity 行，不顺手改 path、outcome 或 resume typed signal。单条 trace summary 的输出字段较多，按语义分组逐步收口比一次性做大 snapshot 更稳。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli trace_identity
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
