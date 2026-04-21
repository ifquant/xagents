# 0196 稳定 resume-append 文档表述

## 背景

README 中有一句“对于前一轮刚进入 trace detail 的 `resume-append-plan`”。这种写法适合提交说明，但不适合长期 README。

随着后续提交继续推进，“前一轮刚进入”会越来越像过期时间戳，而不是稳定的能力说明。

## 本次修改

- 将这句改为“对于 trace detail 中的 `resume-append-plan`”

## 取舍

这次只去掉时间性表述，不改变关于 `trace_resumed_appends`、`--resumed-append-min`、`--resumed-append-max` 和 `resumed-append-plans` 排序的说明。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "对于 trace detail 中的 `resume-append-plan`" in text
assert "对于前一轮刚进入 trace detail 的 `resume-append-plan`" not in text
PY

cargo fmt --check
git diff --check
```

