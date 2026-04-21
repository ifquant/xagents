# 0190 同步 comparison delta 输出清单

## 背景

`trace-search` 的 baseline comparison 已经会输出多类 typed delta，例如：

- `delta_resume_provenance_*`
- `delta_plan_control_kind_*`
- `delta_resume_confirmation_source_*`

但 README 的 comparison 示例清单还只列了 path / outcome / stop / dominant pattern / resumed append / group / bucket 等字段，漏掉了这些已经由 CLI 打印的 typed delta。

这会让读者误以为 comparison 只覆盖一部分聚合维度。

## 本次修改

- 在 README 的 comparison 返回清单中补充：
  - `delta_plan_control_kind_*`
  - `delta_resume_provenance_*`
  - `delta_resume_confirmation_source_*`

## 取舍

这次只同步已经存在的 CLI 输出，不新增 comparison 行为，也不扩展新的 query 组合。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
for needle in [
    "delta_plan_control_kind_*",
    "delta_resume_provenance_*",
    "delta_resume_confirmation_source_*",
]:
    assert needle in text
PY

cargo fmt --check
git diff --check
```

