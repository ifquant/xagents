# 0197 稳定 provider capability 文档表述

## 背景

README 的 provider / model response 小节还有几处提交相对表述：

- `最新一轮里`
- `再下一轮里`

这些说法适合 commit tutorial，但不适合长期 README。后续提交继续增加后，它们会变成过期时间线。

## 本次修改

- 将 `ModelResponse` mode-specific payload 的描述改成稳定能力说明
- 将 `complete(...)` 分离为 `plan(...)` / `critique(...)` 的描述改成稳定状态
- 将 profile 装配层的描述从“最新一轮”改成“已经进入”

## 取舍

这次只改文档措辞，不改变关于 `ModelResponse`、`ModelProvider::plan(...)`、`ModelProvider::critique(...)`、`planner_brain_binding` 或 `critic_brain_binding` 的技术内容。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "最新一轮里，`ModelResponse`" not in text
assert "再下一轮里，这两种 mode" not in text
assert "最新一轮里，这组 capability" not in text
assert "`ModelResponse` 也不再只是" in text
PY

cargo fmt --check
git diff --check
```

