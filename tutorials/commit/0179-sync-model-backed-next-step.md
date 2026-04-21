# 0179 - 同步 model-backed planner 下一步描述

## 背景

README 的“下一步方向”里仍然写着：

- 把当前 placeholder `model-backed` planner 替换成真实模型驱动的 planner 输出协议

这句话已经不够准确。当前 `model-backed` 已经是 runtime 里的正式 `PlannerRouter` binding，它会：

- 从 profile 解析 `planner_brain_binding`
- 优先调用 `ModelProvider::plan(...)`
- 否则读取 `ModelResponseKind::PlannerArtifact`
- 最后才回退解析 completion 里的 `PlanningArtifact` / `PlanDecision`

真正还是 placeholder 的，是默认 profile 里绑定的 `model.stub` provider，而不是 `model-backed` router 这个机制本身。

## 改动

这次只更新 README 的“下一步方向”：

- 把“替换 placeholder `model-backed` planner”改成“给 `model-backed` planner 接入真实 model provider”
- 明确目标是让 `planner_model.plan(...)` 或 typed `PlannerArtifact` 输出替换默认 `model.stub`

没有改 runtime 或 brains 代码。

## 入门补充：router 和 provider 不是同一个层

`model-backed` 是 planner router，它负责把 planner 请求交给 profile 绑定的 model provider，并把 provider 输出解释成 `PlanningArtifact`。

`model.stub` 是当前默认绑定的占位 provider。它让系统在没有真实模型接入时仍可跑通骨架和测试，但它不是最终模型能力。

因此后续真正要替换的是 provider adapter，而不是 router 机制。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "给 `model-backed` planner 接入真实 model provider" in readme
assert "planner_model.plan(...)" in readme
assert "model.stub" in readme
assert "替换成真实模型驱动的 planner 输出协议" not in readme
PY
```

## 未覆盖项

- 没有接入真实 model provider
- 没有改 `ModelBackedPlannerRouter`
- 没有改 profile 默认绑定
