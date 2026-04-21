# 0297 同步 README 的 compaction schema 说明

## 背景

上一轮已经把 `SessionCompaction` 加进 `xagents-cli schema` 的 bundle 输出，顶层 key 新增为 `session_compaction`。

README 还停留在旧描述：

- 顶部能力摘要只写到 snapshot schema
- schema 命令说明只列出四个顶层 key

这会让读者误以为 compaction 文件没有公开 schema，和实际 CLI 输出不一致。

## 本次修改

- 将 README 能力摘要更新为 `event / tool call / tool result / snapshot / compaction schema 导出`。
- 在 schema bundle 顶层 key 列表中补充 `session_compaction`。

## 设计原则

schema bundle 是外部工具对接协议面的入口。每次新增顶层 schema，都应该同步 README 的简表，否则用户需要运行命令或读源码才能发现变化。

这次只更新文档，不改变协议或 CLI 行为。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "snapshot / compaction schema" in text
for key in ["`execution_event`", "`tool_call`", "`tool_result`", "`session_snapshot`", "`session_compaction`"]:
    assert key in text
PY
```
