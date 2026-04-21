# 0201 稳定 profile 装配文档表述

## 背景

README 的 profile 装配小节还有一句：

```text
这一步的目的，是把“agent 如何装配”从代码硬编码提升成外部配置入口
```

“这一步”是提交相对措辞。放在长期 README 里，读者并不知道它指哪一步，也不需要知道提交顺序。

## 本次修改

- 将这句改为当前能力描述：这些 profile 字段把 agent 装配从代码硬编码提升成外部配置入口

## 取舍

这次只改 README 措辞，不改变 profile 字段列表，也不改变 profile 加载或校验逻辑。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "这些 profile 字段把“agent 如何装配”从代码硬编码提升成外部配置入口" in text
assert "这一步的目的" not in text
PY

cargo fmt --check
git diff --check
```

