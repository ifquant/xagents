# 0188 澄清 trace group-by 文档边界

## 背景

`trace-search --group-by` 现在支持的取值已经不少。CLI help 会完整列出所有 enum 值，但 README 里只展示了常用入口和几条主线复合维度。

这本身是合理的：README 不应该继续扩成 path / outcome / resume / control 的笛卡尔积清单。但如果不说明边界，读者可能把 README 示例误认为完整支持列表。

## 本次修改

- 在 README 的 trace-search group-by 示例后补一句边界说明
- 明确完整枚举以 `xagents-cli trace-search --help` 为准
- 将 `grouped_counts` 的表述从“这几类 key”改为“常见的 key 形态”，避免暗示列表完整

## 取舍

这次没有把 CLI 当前所有 30 个 group-by 值都复制进 README。原因是：

- CLI help 已经是 clap enum 的真实输出
- README 复制完整枚举很容易再次过期
- 项目之前已经明确不继续扩更多 query 笛卡尔积文档面

README 更适合解释如何使用和如何理解输出，完整参数枚举交给 `--help`。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "完整的 `--group-by` 取值以 `xagents-cli trace-search --help` 输出为准" in text
assert "常见的 key 形态包括" in text
PY

cargo run -q -p xagents-cli -- trace-search --help
```

