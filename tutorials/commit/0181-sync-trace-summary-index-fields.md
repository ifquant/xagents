# 0181 - 同步 trace summary 索引字段说明

## 背景

README 里关于 `trace-summaries/<session-id>.json` 的说明还写着“只保存最小浏览信息”，并只列了：

- `trace_id`
- `request`
- `path`
- `instruction`
- `outcome`
- `event_count`

但当前 `PlanningTraceSummary` 已经承担了更多 query / aggregate 维度，例如：

- `plan_control_kind`
- `resume_provenance`
- `resume_confirmation_source`
- `resume_stop_reason`
- `dominant_resume_stop_reason`
- `dominant_resume_confirmation_pattern`
- `planner_rounds_consumed`
- `non_consuming_resumed_count`
- `status_answer_count`
- `resumed_append_count`
- `last_updated_at_ns`

继续说“最小浏览信息”会低估这个索引的正式查询职责。

## 改动

这次只更新 README：

- 把 trace summary index 描述改成“summary/query 所需的轻量字段，而不是完整事件链”
- 补充当前关键 `PlanningTraceSummary` 字段列表

没有改 session 存储格式。

## 入门补充：轻量 summary 不是完整 trace

`trace-summaries/` 的目标是让列表、筛选、排序、聚合和跨 session 搜索不必每次扫描完整 event log。

它保存了 query 需要的一等 typed 字段，但不替代完整事件链。需要看 detail 时，仍然应该用：

```bash
xagents-cli trace <session-id> <trace-id>
```

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
for needle in [
    "summary/query 所需的轻量字段",
    "plan_control_kind",
    "dominant_resume_confirmation_pattern",
    "planner_rounds_consumed",
    "last_updated_at_ns",
]:
    assert needle in readme
assert "只保存最小浏览信息" not in readme
PY
```

## 未覆盖项

- 没有改 `PlanningTraceSummary`
- 没有改 trace summary index 文件格式
- 没有改 CLI trace 输出
