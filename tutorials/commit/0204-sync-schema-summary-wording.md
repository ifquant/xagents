# 0204 同步 schema 摘要表述

## 背景

README 顶部能力清单里写的是：

```text
event / tool / snapshot schema 导出
```

但当前 schema bundle 的顶层 key 已经明确是：

- `execution_event`
- `tool_call`
- `tool_result`
- `session_snapshot`

把 `tool` 泛称拆成 `tool call / tool result`，能让顶部摘要和实际 bundle key 更一致。

## 本次修改

- 将 README 顶部 schema 摘要改成 `event / tool call / tool result / snapshot schema 导出`

## 取舍

这次只改 README 摘要，不改变 schema bundle。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "event / tool call / tool result / snapshot schema 导出" in text
assert "event / tool / snapshot schema 导出" not in text
PY

cargo fmt --check
git diff --check
```

