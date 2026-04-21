# 0177 - 同步 README brains 状态摘要

## 背景

README 顶部“当前状态”里仍然写着：

- `BrainProvider` 三层接口占位

但当前 `crates/brains` 已经不是一个含糊的 `BrainProvider` 占位层。实际源码里已经有：

- `ModelProvider`
- `KnowledgeProvider`
- `ActionProvider`
- `BrainRegistry`
- `BrainProviders`
- `planner_brain_binding`
- `critic_brain_binding`

README 后面的 `brains` 小节已经比较准确地描述了这些能力，只有顶部摘要还停留在早期措辞。

## 改动

这次只更新 README 顶部状态清单：

- 把旧的 `BrainProvider` 占位描述改成三类 provider trait
- 补上 `BrainRegistry` binding registry
- 补上 planner / critic model binding 装配

没有改 `crates/brains` 源码。

## 入门补充：为什么顶部摘要也要准确

很多读者只会先扫 README 顶部清单，再决定要不要继续读后面的长段落。顶部如果还写“占位”，他们会低估当前 `brains` 层已经完成的接口边界。

这里的改动不是宣称真实 adapter 已完成；只是把“接口与装配层已经落地，真实 provider adapter 仍未完成”这个状态表达得更准确。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "ModelProvider` / `KnowledgeProvider` / `ActionProvider" in readme
assert "BrainRegistry` binding registry" in readme
assert "planner / critic model binding" in readme
assert "`BrainProvider` 三层接口占位" not in readme
PY
```

## 未覆盖项

- 没有实现真实 model / knowledge / action adapters
- 没有改 provider trait
- 没有改 runtime / planner / brains 行为
