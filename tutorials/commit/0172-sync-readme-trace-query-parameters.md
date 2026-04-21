# 0172 - 同步 README trace query 参数说明

## 背景

最近几轮已经把 `trace` / `trace-search` 的 CLI help、边界校验和 bucket 行为逐步补齐，但 README 的参数总览还停留在较早状态。

具体问题是：README 只列了部分 filter 和 group-by，漏掉了已经落地的一等参数，例如：

- `--status-answer-min/max`
- `--resumed-append-min/max`
- `--dominant-resume-confirmation-source`
- `--dominant-resume-confirmation-control-kind`
- `dominant-resume-confirmation-pattern` 相关 group-by
- `resumed-append-state` 相关 group-by

这样会让读 README 的用户以为这些能力只存在于 CLI help 或内部实现里，而不是正式支持的 trace query 面。

## 改动

这次只更新 README：

- 把 `trace` / `trace-search` 参数按用途分组
- 补全 resume / dominant resume / count range / time window / pagination / aggregation 参数
- 补充主要单维和复合 `--group-by` 示例
- 补充 aggregate stats 里 dominant pattern、resumed append state、time bucket 的计数项
- 补充 comparison delta 中 dominant pattern 和 resumed append state 的 delta 项

没有改 CLI、session、runtime 或 planner 行为。

## 入门补充：为什么按用途分组

这类命令参数多，如果直接列长清单，新人很难知道每个参数在做什么。按用途分组之后，可以先判断自己要做的是：

- 过滤 trace
- 看 resume 行为
- 看 dominant typed signal
- 按计数区间缩小范围
- 做时间窗口或 baseline 对比
- 做聚合统计

这比只背参数名更接近实际排障流程。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
for needle in [
    "--status-answer-min/max",
    "--resumed-append-min/max",
    "--dominant-resume-confirmation-source",
    "dominant-resume-confirmation-pattern",
    "path-outcome-resumed-append-state",
    "stats.time_buckets",
]:
    assert needle in readme
PY
```

## 未覆盖项

- 没有改 CLI help 文案
- 没有改 query 输出字段
- 没有改 runtime / planner / brains 行为
