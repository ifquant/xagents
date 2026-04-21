# 0184 - 同步 profile 能力摘要

## 背景

上一轮已经把 README 的 profile 字段清单补齐，加入了：

- `control_plane_policy`
- `planner_brain_binding`
- `critic_brain_binding`

但同一章节下面的“profile 现在可以直接声明”仍然只提到了 worker 派生、critic 介入、子 agent 数量和 planner router，没有提 planner / critic 独立 model binding 和 control-plane budget。

这会让字段清单和能力摘要不一致：读者能看到字段名，却不容易知道它们解决什么问题。

## 改动

这次只更新 README：

- 在 profile 能力摘要里补上 planner / critic 分别使用哪个 model-capable binding
- 补上 planner / critic 各自的 timeout 和 budget

没有改 profile JSON 或 runtime。

## 入门补充：control plane 为什么要和 worker path 分开

worker path 的 `timeout_secs` / `budget.max_steps` 控制执行链路。

planner / critic 属于 control plane。它们需要自己的 round 数、review 数和 timeout，否则一次规划或审查很容易和普通执行预算互相污染。

把这些能力放进 profile，后续不同领域 agent 可以用不同的规划/审查成本模型。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "planner / critic 分别使用哪个 model-capable binding" in readme
assert "planner / critic 各自的 timeout 和 budget" in readme
PY
```

## 未覆盖项

- 没有改 profile JSON
- 没有改 runtime control-plane budget 逻辑
- 没有改 planner / critic provider selection
