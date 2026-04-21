# 0168 - 澄清 README trace quick-start 语义

## 背景

README 的 quick-start 同时展示了显式工具前缀任务和 `trace` 命令。实际验证时，`shell:` 这类显式工具任务可以直接走工具执行路径，不一定经过 planner，因此后续执行 `trace <session-id>` 可能返回 `total=0`。

这个结果不是 trace 功能损坏，而是 session 没有产生 planning trace。README 如果不说明这一点，新读者可能会把一个正常的直通执行路径误判成查询失败。

## 改动

这次只更新 README：

- 说明 `shell:` / `search:` 这类显式工具前缀任务可能不生成 planning trace
- 说明 `trace <session-id>` 返回 `total=0` 在这种情况下是正常结果
- 提醒需要观察 planner trace 时，应使用自然语言任务或让 profile 决定 route
- 提醒 detail 查询需要从 trace 列表复制返回的 `trace_id`

没有改 CLI、runtime、planner 或 session 查询逻辑。

## 入门补充：为什么直通任务可能没有 planning trace

`xagents` 里 session 是更宽的运行记录，planning trace 是 planner 决策链的可观察记录。一个 session 可以包含工具执行事件，但如果这次任务是显式工具前缀触发的直通路径，就可能没有 planner 节点。

因此两者不是一一对应关系：

- `resume <session-id>` 用来查看 session 运行结果和事件快照
- `trace <session-id>` 用来查看这个 session 中实际产生过的 planner trace

如果一个 session 没有 planner trace，`trace` 输出空列表是正确行为。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
for needle in ["total=0", "shell:", "search:", "trace_id"]:
    assert needle in readme
PY
```

## 未覆盖项

- 没有新增 planner-routed 示例命令
- 没有改 trace 输出格式
- 没有改 session/query/runtime/brains 行为
