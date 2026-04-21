# 0226 覆盖 aggregate option 输出行

## 背景

`trace-search` aggregate 输出里还有两条选项回显行：

- `stats_bucket_size_ns`
- `stats_top_groups_limit`

它们不是分布 map，而是告诉读者当前结果使用了哪些聚合选项。前一轮已经覆盖 bucket map 输出，这次把这两个 option echo 行也补上测试。

## 本次修改

- 新增 `aggregate_option_lines(...)`
- `print_global_trace_query_result(...)` 通过 helper 打印 bucket size 和 top groups limit
- 新增单测覆盖两个选项都存在的输出顺序
- 新增单测覆盖两个选项都不存在时不输出任何行

## 取舍

这次没有给 comparison baseline 额外增加 option 行。当前 CLI 只输出 current stats 的 aggregate option echo，本次只锁定既有行为，不扩展输出协议。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli aggregate_option_output
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
