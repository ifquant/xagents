# 0189 同步 top-groups-limit 的裁剪范围

## 背景

README 里对 `trace-search --top-groups-limit` 的说明还停留在早期聚合字段：

- `path_counts`
- `outcome_counts`
- `grouped_counts`
- `time_buckets`

但当前 `PlanningTraceAggregateStats` 已经有更多 typed count map，例如：

- `plan_control_kind_counts`
- resume provenance / source / stop reason counts
- dominant resume stop / confirmation pattern counts
- resumed append state counts
- stop-aware outcome counts

实现里 `top_groups_limit` 会统一裁剪这些 count map，而不只是 README 原来列出的四类。

## 本次修改

- 更新 README 的 `--top-groups-limit` 说明
- 明确它会裁剪 path / outcome / plan-control / resume / stop typed counts、`grouped_counts` 和 `time_buckets`

## 取舍

这里没有逐个复制所有 struct 字段名。字段还会继续演进，README 只需要表达用户可依赖的语义：这个参数是聚合统计的通用 top-N 裁剪开关，而不是只作用于少数旧字段。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "plan_control_kind_counts" in text
assert "各类 resume / stop typed counts" in text
assert "都裁成按频次排序后的 top N" in text
PY

cargo fmt --check
git diff --check
```

