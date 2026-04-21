# 0237 覆盖 raw trace 完整输出

## 背景

前两轮覆盖了 trace summary 和 trace query result 的组合输出。raw trace 侧此前已经分别覆盖 header 和 node 行，但 `print_trace(...)` 仍然自己组合 header 与 nodes。

这次把 raw trace 的完整输出也抽成纯 formatter，避免未来调整 raw event 视图时只测到局部行、漏掉整体顺序。

## 本次修改

- 新增 `raw_trace_lines(...)`，按 header 在前、nodes 在后的顺序组合 raw trace 输出。
- `print_trace(...)` 改为只逐行打印 `raw_trace_lines(...)` 的结果。
- 新增单测覆盖一条 `MessageMerged` 事件对应的完整 raw trace 输出。

## 取舍

这次只改变 CLI 输出组装方式，不改变 `PlanningTraceRecord::nodes()` 的事件到 node 映射，也不新增 raw trace 节点类型。

一个小知识点：完整组合测试适合覆盖“顺序契约”，而局部 helper 测试适合覆盖“字段格式契约”。两者一起用，可以避免 formatter 重构时漏掉跨段顺序。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli raw_trace
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
