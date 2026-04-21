# 0198 稳定 control-plane 文档表述

## 背景

README 的 control-plane 小节还有两处时间线式表述：

- `再下一轮里`
- `再往前一轮`

这些说法会把 README 变成提交日志。长期文档更应该说明当前能力，而不是按历史提交顺序描述。

## 本次修改

- 将控制面装配进入 independent policy 的描述改成稳定状态
- 将控制面 budget 进入显式协议的描述改成稳定状态

## 取舍

这次没有改任何字段名或行为说明。`control_plane_policy.*`、`PlannerContextPacket.control_plane_budget`、`CoordinatorObservationRecorded.control_plane_budget` 和 `PlannerDecisionRecorded.control_plane_budget` 的说明保持不变。

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
assert "再下一轮里，这组控制面装配" not in text
assert "再往前一轮，这组控制面预算" not in text
assert "这组控制面装配也已经进入独立 policy 层" in text
assert "这组控制面预算也已经进入显式协议" in text
PY

cargo fmt --check
git diff --check
```

