# 0195 刷新 trace-search 聚合统计表述

## 背景

README 里仍把 `trace-search` 输出描述成“最小聚合统计”。这在早期只有 path / outcome / time bucket 时是准确的。

现在这段清单已经包括：

- planner round / status answer / resumed append 标量统计
- plan-control / resume / stop typed count maps
- path / outcome / grouped / time bucket 统计
- optional bucket/top-N echo 字段

继续称为“最小聚合统计”会低估当前查询面的完整程度。

## 本次修改

- 将 `trace-search` 结果说明从“最小聚合统计”改成“聚合统计”

## 取舍

这只是状态描述同步，不改变任何 CLI 或 session 行为。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "`trace-search` 结果现在还会直接附带聚合统计" in text
assert "`trace-search` 结果现在还会直接附带最小聚合统计" not in text
PY

cargo fmt --check
git diff --check
```

