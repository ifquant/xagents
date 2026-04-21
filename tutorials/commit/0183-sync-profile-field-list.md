# 0183 - 同步 README profile 字段清单

## 背景

README 的 Profile 装配章节列出了当前 profile 固定的装配维度，但清单漏掉了几个已经落地的正式字段：

- `control_plane_policy`
- `planner_brain_binding`
- `critic_brain_binding`

这些字段在后文已经有解释，实际 profile JSON 里也存在：

- `profiles/coding-default.json`
- `profiles/domain-blank.json`

如果顶部清单漏掉它们，读者可能误以为 planner / critic timeout、planner round budget、planner model binding 和 critic model binding 还不是 profile 配置面的一部分。

## 改动

这次只更新 README：

- 在 profile 装配维度清单中补上 `control_plane_policy`
- 补上 `planner_brain_binding`
- 补上 `critic_brain_binding`

没有改 profile JSON 或 core profile schema。

## 入门补充：为什么这些字段是一等装配维度

`planner_router_binding` 决定用哪个 planner router。

`planner_brain_binding` 和 `critic_brain_binding` 决定 planner / critic 具体用哪个 model-capable provider。

`control_plane_policy` 决定 planner / critic 的独立 timeout 和预算。它们一起把 control plane 从 worker path 的普通 `timeout_secs` / `budget.max_steps` 中拆出来。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
for needle in [
    "- `control_plane_policy`",
    "- `planner_brain_binding`",
    "- `critic_brain_binding`",
]:
    assert needle in readme
PY
```

## 未覆盖项

- 没有改 profile JSON
- 没有改 `AgentProfile` schema
- 没有改 runtime profile validation
