# 0193 同步 aggregate option stats 输出

## 背景

`xagents-cli trace-search` 在设置了聚合选项时，还会把选项本身回显到统计输出里：

- `stats_bucket_size_ns=<value>`
- `stats_top_groups_limit=<value>`

README 的 aggregate stats 清单已经列出了 `stats.time_buckets` 和 `stats.grouped_counts`，但还没列出这两个 option echo 字段。

## 本次修改

- 在 README 的 aggregate stats 清单中补充：
  - `stats.bucket_size_ns`
  - `stats.top_groups_limit`

## 取舍

这两个字段是 optional 输出：只有用户传了对应参数时 CLI 才会打印。README 这里把它们放进 aggregate stats 清单，是为了说明输出形态，而不是承诺每次查询都会出现。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "stats.bucket_size_ns" in text
assert "stats.top_groups_limit" in text
PY

cargo fmt --check
git diff --check
```

