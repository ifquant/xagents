# 0200 稳定停止策略文档表述

## 背景

README 末尾的停止策略小节还有一句：

```text
这一步又补了一层更保守的停止策略
```

这类“这一步”表述适合 commit tutorial，但在 README 里会随着后续提交变得含糊。长期文档应说明当前 runtime 保留了什么策略，而不是暗示某个历史步骤。

## 本次修改

- 将这句改为 `runtime 还保留了一层更保守的停止策略`

## 取舍

这次只改措辞，不改变关于 `prompt`、`source_request`、follow-up worker turn 和停止策略的技术说明。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "runtime 还保留了一层更保守的停止策略" in text
assert "这一步又补了一层更保守的停止策略" not in text
PY

cargo fmt --check
git diff --check
```

