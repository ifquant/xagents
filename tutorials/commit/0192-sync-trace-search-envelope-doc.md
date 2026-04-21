# 0192 同步 trace-search envelope 输出

## 背景

`xagents-cli trace-search` 的输出不只有 aggregate stats。它在统计前还会打印一组查询 envelope 字段：

- `sessions`
- `matched_sessions`
- `total`
- `offset`
- `returned`

README 原来只列了 `matched_sessions`，容易让读者漏掉分页和全局命中数的含义。

## 本次修改

- 在 README 的 `trace-search` 输出清单中补充：
  - `sessions`
  - `total`
  - `offset`
  - `returned`

## 取舍

这次只同步 CLI 已有输出，不改查询行为，也不新增字段。`sessions` 是 CLI 对 `GlobalPlanningTraceQueryResult.total_sessions` 的打印名，因此 README 这里按 CLI 输出名记录。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
for needle in ["`sessions`", "`matched_sessions`", "`total`", "`offset`", "`returned`"]:
    assert needle in text
PY

cargo fmt --check
git diff --check
```

