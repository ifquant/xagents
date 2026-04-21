# 0191 同步 aggregate stats 输出清单

## 背景

README 的 `trace-search` aggregate stats 清单已经列出了 typed count maps，但漏掉了 CLI 当前也会打印的一些基础统计：

- planner round 总量
- consuming trace 数
- non-consuming resumed 总量和 trace 数
- status answer 总量和 trace 数
- `grouped_counts`

这些字段已经是 `PlanningTraceAggregateStats` 的正式成员，也会被 `xagents-cli trace-search` 打印出来。

## 本次修改

- 在 README 的 aggregate stats 清单中补充 planner / resumed / status-answer 标量统计
- 补充 `stats.grouped_counts`

## 取舍

这次只同步已存在输出，不改变 session 聚合逻辑，也不新增任何 query 参数或 group-by 组合。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
for needle in [
    "stats.planner_rounds_consumed_total",
    "stats.non_consuming_resumed_total",
    "stats.status_answer_total",
    "stats.grouped_counts",
]:
    assert needle in text
PY

cargo fmt --check
git diff --check
```

