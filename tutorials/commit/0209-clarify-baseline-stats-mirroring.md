# 0209 说明 baseline stats 镜像口径

## 背景

上一轮已经把 `trace-search` comparison 输出中的 baseline status-answer 行用测试锁住：

- `baseline_stats_status_answer_total`
- `baseline_stats_status_answer_traces`

README 里虽然已经写了 comparison 会返回 `baseline_stats.*`，但这句话对新读者来说偏抽象。尤其是在 CLI 输出里，当前窗口字段是扁平的 `stats_*` 行，而 baseline 字段会以 `baseline_stats_*` 形式出现。如果文档不说明“baseline stats 镜像当前 stats 口径”，读者容易误以为 status-answer 统计只在当前窗口存在。

## 本次修改

- 在 comparison 输出说明中补一句：`baseline_stats.*` 会镜像当前窗口的主要 `stats_*` 口径
- 显式列出 status-answer 相关 baseline 字段作为例子
- 继续把 `delta_*` 定义保持为 `current - baseline`

## 取舍

这次没有展开列出所有 `baseline_stats_*` 字段。原因是字段数量已经比较多，README 主线应该说明机制和几个关键例子，而不是复制 CLI 输出清单。真正需要稳定逐行格式的地方，仍然应该放在 CLI 测试里。

## 验证

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "baseline_stats_status_answer_total" in readme
assert "baseline_stats_status_answer_traces" in readme
assert "current_window_count - baseline_window_count" in readme
PY
git diff --check
```
