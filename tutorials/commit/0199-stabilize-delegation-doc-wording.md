# 0199 稳定 delegation 文档表述

## 背景

README 的 control observation / delegation 小节还保留了几处提交相对时间词：

- `再往前一层`
- `最近几轮`
- `最新两轮`

这些词会让 README 像提交流水账。长期文档应该说明当前能力边界，而不是暗含“上一轮/这一轮”的历史顺序。

## 本次修改

- 将 prepared coordinator turn 的描述改成当前策略描述
- 将 delegation contract / merge 策略的描述改成稳定能力描述
- 将 provider typed response continuation 的描述从时间线叙述改成当前状态

## 取舍

这次只改措辞，不改变以下技术内容：

- prepared coordinator turn
- `DelegationRequest.result_contract`
- `DelegationResult` / `DelegationObservation.result_payload`
- `DelegationResultKind` 分化
- provider typed response 和 `merge_directive`

## 验证

```bash
python3 - <<'PY'
from pathlib import Path
text = Path("README.md").read_text()
for stale in ["再往前一层", "最近几轮", "最新两轮"]:
    assert stale not in text
assert "delegation 的输入输出合同和 merge 策略也已经进一步结构化" in text
assert "这层 continuation 也已经不再只是 provider 返回 JSON 的约定" in text
PY

cargo fmt --check
git diff --check
```

