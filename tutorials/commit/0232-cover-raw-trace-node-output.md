# 0232 覆盖 raw trace node 输出行

## 背景

上一轮覆盖了 raw trace header。这次覆盖每个 raw trace node 的三行输出：

- `node[index].kind`
- `node[index].event`
- `node[index].summary`

这些行是 `xagents-cli trace <id>` 的底层事件视图，方便从原始事件回看 planner / runtime 的实际执行链。

## 本次修改

- 新增 `raw_trace_node_lines(...)`
- `print_trace(...)` 通过 helper 打印每个 node 的 kind / event / summary
- 新增单测锁住 node 输出 key 形态和 `PlanningTraceNodeKind` 的 CLI 字符串格式

## 取舍

这次只做输出格式稳定性，不改变 `trace.nodes()` 的构建逻辑，也不新增 trace node 类型。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli raw_trace_node
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
