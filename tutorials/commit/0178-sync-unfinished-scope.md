# 0178 - 同步 README 未完成范围

## 背景

README 顶部“当前还没有做的部分”里仍然写着：

- 真正的 sub-agent 扩张策略
- 真正的 summarize / context compaction 策略

但当前代码和 README 后文已经显示，事情比这个早期描述更细：

- runtime 已经有 `AgentSpawned`、`DelegationRequested`、`DelegationCompleted`
- planner 已经可以产出 `TaskStepKind::Delegation`
- delegation request / result / observation 已经有 typed contract
- compaction 已经有轻量 history window 和 `SessionMemoryPacket`

所以“完全没做 sub-agent / compaction”已经不准确。更准确的未完成项是：还没有独立 child session 生命周期、更完整多 agent 调度策略，以及真实模型驱动的 summarize / context compaction。

## 改动

这次只更新 README：

- 把未完成项里的 sub-agent 描述改成“独立 child session 生命周期和更完整多 agent 调度策略”
- 把 compaction 描述改成“真实模型驱动的 summarize / context compaction 策略”
- 把下一步方向里的 `BrainRegistry` 旧表述改成接入真实 provider adapters 和区分 provider 实例生命周期

没有改 runtime、session、brains 或 core 代码。

## 入门补充：为什么要区分“已落地 contract”和“完整生命周期”

delegation contract 已经说明系统知道如何表达委托、记录委托事件、接收委托结果，并把结果作为 typed observation 回流给 planner。

但这还不等于完整的 sub-agent 系统。完整版本还需要更清晰的 child session 生命周期、跨 agent 调度策略、资源预算、错误隔离和更完整的并发语义。

因此 README 应该承认 contract 已落地，同时把真正没完成的范围说清楚。

## 验证

本提交本地验证：

```bash
cargo fmt --check
python3 - <<'PY'
from pathlib import Path
readme = Path("README.md").read_text()
assert "独立 child session 生命周期" in readme
assert "真实模型驱动的 summarize" in readme
assert "接入真实 model / knowledge / action adapters" in readme
assert "真正的 sub-agent 扩张策略" not in readme
PY
```

## 未覆盖项

- 没有实现独立 child session 生命周期
- 没有改 delegation contract
- 没有改 compaction 行为
