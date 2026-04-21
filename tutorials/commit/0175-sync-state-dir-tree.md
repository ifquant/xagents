# 0175 - 同步 README 状态目录树

## 背景

README 的快速开始部分列出了默认 `.xagents-state/` 目录结构，但这个结构还停留在早期版本，只包含：

- `events/`
- `compactions/`
- `snapshots/`

后续 session 层已经新增了按 session 落盘的 planning trace summary index：

- `trace-summaries/<session-id>.json`

README 后文已经详细说明了这个索引，但快速开始里的目录树没有同步，读者会误以为 trace summary 只是从 event log 临时重建，不是正式落盘结构。

## 改动

这次只更新 README：

- 在默认状态目录树里补上 `trace-summaries/<session-id>.json`
- 保持原有 `events`、`compactions`、`snapshots` 说明不变

没有改 session 存储逻辑。

## 入门补充：为什么 trace summary 单独落盘

event log 是最完整的事实来源，但每次列 trace 都全量扫描事件流会越来越慢。`trace-summaries/` 是一个面向查询的 summary index，让 `trace <session-id>` 和 `trace-search` 可以先读摘要，再在需要 detail 时回到完整事件链。

旧 session 如果没有这个文件，session crate 仍然可以从 event log 回退重建 summary，因此这个目录是加速索引，不是替代事件日志。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "trace-summaries/<session-id>.json" in readme
assert "events/<session-id>.jsonl" in readme
assert "snapshots/<session-id>/<seq>.json" in readme
PY
```

## 未覆盖项

- 没有改 session 存储路径
- 没有改 trace summary index 格式
- 没有改 CLI 行为
